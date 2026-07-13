use crate::output;
use crate::paths;
use crate::queries;
use crate::session;
use crate::source;
use crate::sql;
use crate::symbols;
use anyhow::Result;
use std::collections::HashSet;

type SearchResult = (String, String, String, String); // (path, line, kind, name)

fn is_qualified_pattern(pattern: &str) -> bool {
    pattern.contains('.') && !pattern.contains('/') && !pattern.contains('*')
}

fn search_rank_sql() -> &'static str {
    " ORDER BY CASE WHEN gs.symbol LIKE '%#typeLiteral%' THEN 1 ELSE 0 END, length(gs.symbol)"
}

fn result_key(result: &SearchResult) -> (String, String, String) {
    (result.0.clone(), result.1.clone(), result.3.clone())
}

fn resolve_file_path(
    db: &rusqlite::Connection,
    symbol_str: &str,
    doc_path: Option<&str>,
) -> String {
    if let Some(dp) = doc_path {
        return dp.to_string();
    }
    if let Some(resolved) = queries::resolve_document_path(db, symbol_str) {
        return resolved;
    }
    if let Some(extracted) = symbols::extract_file_path_from_symbol(symbol_str) {
        return extracted;
    }
    "?".to_string()
}

fn is_noisy_symbol(symbol_str: &str) -> bool {
    if symbol_str.ends_with('/') {
        return true;
    }
    if symbol_str.ends_with("/__init__:") {
        return true;
    }
    if symbol_str.contains("typeLiteral")
        && symbols::infer_kind(symbol_str) != symbols::SymbolKind::Property
    {
        return true;
    }
    symbol_str.contains(").(")
}

fn row_to_result(
    db: &rusqlite::Connection,
    project_root: &std::path::Path,
    symbol_id: i64,
    symbol_str: &str,
    start_line: Option<i64>,
    doc_path: Option<&str>,
) -> SearchResult {
    let kind_display = symbols::infer_kind(symbol_str).to_string();
    let symbol_name = symbols::extract_leaf_name(symbol_str);
    if let Some((file_path, resolved_start, _)) =
        source::resolve_def_location(db, project_root, symbol_id, symbol_str)
    {
        (
            file_path,
            format!("{}", resolved_start + 1),
            kind_display,
            symbol_name,
        )
    } else {
        let file_path = resolve_file_path(db, symbol_str, doc_path);
        let line = match start_line {
            Some(sl) => format!("{}", sl + 1),
            None => "?".to_string(),
        };
        (file_path, line, kind_display, symbol_name)
    }
}

fn collect_unique_from_rows(
    db: &rusqlite::Connection,
    project_root: &std::path::Path,
    rows: &[Vec<rusqlite::types::Value>],
    limit: usize,
    kind: Option<&str>,
) -> Vec<SearchResult> {
    let parsed_kind = kind.and_then(symbols::SymbolKind::parse);
    let mut results: Vec<SearchResult> = Vec::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();

    for row in rows {
        if row.len() < 5 {
            continue;
        }
        let symbol_id = match sql::value_to_i64(&row[0]) {
            Some(id) => id,
            None => continue,
        };
        let symbol_str = match sql::value_to_string(&row[1]) {
            Some(s) => s,
            None => continue,
        };
        if is_noisy_symbol(&symbol_str) {
            continue;
        }
        if let Some(k) = parsed_kind {
            if symbols::infer_kind(&symbol_str) != k {
                continue;
            }
        }

        let start_line = sql::value_to_i64(&row[3]);
        let doc_path = sql::value_to_string(&row[4]);
        let result = row_to_result(
            db,
            project_root,
            symbol_id,
            &symbol_str,
            start_line,
            doc_path.as_deref(),
        );
        let key = result_key(&result);
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        results.push(result);
        if results.len() > limit {
            break;
        }
    }

    output::limit_and_warn(results, limit, "results")
}

fn search_results_from_symbols(
    db: &rusqlite::Connection,
    project_root: &std::path::Path,
    symbols: Vec<(i64, String, Option<String>)>,
    limit: usize,
) -> Vec<SearchResult> {
    let mut results: Vec<SearchResult> = Vec::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();

    for (symbol_id, symbol_str, _) in symbols {
        let result = row_to_result(db, project_root, symbol_id, &symbol_str, None, None);
        let key = result_key(&result);
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        results.push(result);
        if results.len() > limit {
            break;
        }
    }

    output::limit_and_warn(results, limit, "results")
}

pub fn main(
    pattern: Vec<String>,
    kind: Option<String>,
    limit: usize,
    path: Option<String>,
    names_only: bool,
    paths_only: bool,
) -> Result<()> {
    if let Some(ref k) = kind {
        if symbols::SymbolKind::parse(k).is_none() {
            eprintln!("Invalid kind: {}", k);
            std::process::exit(2);
        }
    }

    let (db, project_root) = session::setup()?;
    let path_scope = path.as_deref();
    let kind_ref = kind.as_deref();

    let mut resolved_symbols: Vec<(i64, String, Option<String>)> = Vec::new();
    let mut like_patterns: Vec<String> = Vec::new();

    for pat in &pattern {
        if is_qualified_pattern(pat) {
            let syms = queries::resolve_symbol(&db, pat, kind_ref, Some(limit + 1), path_scope)?;
            if !syms.is_empty() {
                resolved_symbols.extend(syms);
                continue;
            }
        }
        like_patterns.push(pat.clone());
    }

    if !resolved_symbols.is_empty() && like_patterns.is_empty() {
        let results = search_results_from_symbols(&db, &project_root, resolved_symbols, limit);
        print_formatted_results(results, names_only, paths_only);
        return Ok(());
    }

    let prefill = if resolved_symbols.is_empty() {
        Vec::new()
    } else {
        search_results_from_symbols(&db, &project_root, resolved_symbols, limit)
    };

    if like_patterns.is_empty() {
        if prefill.is_empty() {
            let pattern_str = pattern
                .iter()
                .map(|p| format!("'{}'", p))
                .collect::<Vec<_>>()
                .join(" or ");
            eprintln!("No symbols found matching {}", pattern_str);
            std::process::exit(1);
        }
        print_formatted_results(prefill, names_only, paths_only);
        return Ok(());
    }

    let (_path_clause, path_params) = paths::path_filter_sql(&db, path_scope, "d")?;
    let kind_clause = if let Some(ref k) = kind {
        symbols::kind_sql_clause(k).to_string()
    } else {
        String::new()
    };
    let join_docs = " LEFT JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id LEFT JOIN documents d ON der.document_id = d.id";

    let mut pattern_clauses: Vec<String> = Vec::new();
    let mut pattern_params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    for pat in &like_patterns {
        let escaped = sql::escape_like(pat);
        pattern_clauses.push("gs.symbol LIKE ? ESCAPE '\\'".to_string());
        pattern_params.push(Box::new(format!("%{}%", escaped)));
    }
    for p in path_params {
        pattern_params.push(Box::new(p));
    }

    let where_clause = pattern_clauses.join(" OR ");
    let scan_limit = std::cmp::max(limit * 50, 1000);

    let sql_query = format!(
        "SELECT gs.id, gs.symbol, gs.display_name, der.start_line, d.relative_path FROM global_symbols gs {} WHERE ({}){}{} LIMIT ?",
        join_docs, where_clause, kind_clause, search_rank_sql()
    );
    pattern_params.push(Box::new(scan_limit as i64));

    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        pattern_params.iter().map(|p| p.as_ref()).collect();
    let rows = sql::query_all(&db, &sql_query, &param_refs)?;

    if rows.is_empty() && prefill.is_empty() {
        let pattern_str = like_patterns
            .iter()
            .map(|p| format!("'{}'", p))
            .collect::<Vec<_>>()
            .join(" or ");
        if let Some(ref k) = kind {
            eprintln!("No {} symbols found matching {}", k, pattern_str);
        } else {
            eprintln!("No symbols found matching {}", pattern_str);
        }
        std::process::exit(1);
    }

    let mut results = collect_unique_from_rows(&db, &project_root, &rows, limit, kind_ref);

    if results.is_empty() && prefill.is_empty() {
        let pattern_str = like_patterns
            .iter()
            .map(|p| format!("'{}'", p))
            .collect::<Vec<_>>()
            .join(" or ");
        if let Some(ref k) = kind {
            eprintln!("No {} symbols found matching {}", k, pattern_str);
        } else {
            eprintln!("No symbols found matching {}", pattern_str);
        }
        std::process::exit(1);
    }

    let final_results = if prefill.is_empty() {
        results
    } else {
        let seen: HashSet<(String, String, String)> = prefill.iter().map(result_key).collect();
        let mut merged = prefill;
        for r in results.drain(..) {
            if !seen.contains(&result_key(&r)) {
                merged.push(r);
            }
        }
        merged.into_iter().take(limit).collect()
    };

    print_formatted_results(final_results, names_only, paths_only);
    Ok(())
}

fn print_formatted_results(results: Vec<SearchResult>, names_only: bool, paths_only: bool) {
    if paths_only {
        let mut unique_paths: Vec<String> = results
            .into_iter()
            .filter_map(|(p, _, _, _)| if p != "?" { Some(p) } else { None })
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        unique_paths.sort();
        for path in unique_paths {
            println!("{}", path);
        }
    } else if names_only {
        for (_, _, _, name) in results {
            println!("{}", name);
        }
    } else {
        for (file_path, line, kind, name) in results {
            println!("{}:{} {} {}", file_path, line, kind, name);
        }
    }
}
