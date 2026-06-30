use crate::output;
use crate::paths;
use crate::queries;
use crate::session;
use crate::source;
use crate::sql;
use crate::symbols;
use anyhow::Result;

fn is_qualified_pattern(pattern: &str) -> bool {
    pattern.contains('.') && !pattern.contains('/') && !pattern.contains('*')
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

    // Separate qualified vs non-qualified patterns (matches Python logic)
    let mut resolved_symbols: Vec<(i64, String, Option<String>)> = Vec::new();
    let mut like_patterns: Vec<String> = Vec::new();

    for pat in &pattern {
        if is_qualified_pattern(pat) {
            let syms =
                queries::resolve_symbol(&db, pat, kind.as_deref(), Some(limit + 1), path_scope)?;
            if !syms.is_empty() {
                resolved_symbols.extend(syms);
                continue;
            }
        }
        like_patterns.push(pat.clone());
    }

    // If all patterns were qualified and resolved, use symbol-based results
    if !resolved_symbols.is_empty() && like_patterns.is_empty() {
        let results = output::limit_and_warn(resolved_symbols, limit, "results");
        print_results(&db, &project_root, results, names_only, paths_only);
        return Ok(());
    }

    // Build combined SQL query for like_patterns (matches Python's OR-based approach)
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
    let fetch_limit = std::cmp::max(limit + 1, limit * 5 + 1);

    let sql_query = format!(
        "SELECT gs.id, gs.symbol, gs.display_name, der.start_line, d.relative_path FROM global_symbols gs {} WHERE ({}){} {}",
        join_docs, where_clause, kind_clause, "LIMIT ?"
    );
    pattern_params.push(Box::new(fetch_limit as i64));

    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        pattern_params.iter().map(|p| p.as_ref()).collect();
    let rows = sql::query_all(&db, &sql_query, &param_refs)?;

    if rows.is_empty() && resolved_symbols.is_empty() {
        let pattern_str = pattern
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

    // Process rows from combined query
    let mut results: Vec<(String, String, String, String)> = Vec::new(); // (path, line, kind, name)
    for row in &rows {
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
        let start_line = sql::value_to_i64(&row[3]);
        let doc_path = sql::value_to_string(&row[4]);

        if is_noisy_symbol(&symbol_str) {
            continue;
        }

        let kind_display = symbols::infer_kind(&symbol_str).to_string();
        let symbol_name = symbols::extract_leaf_name(&symbol_str);

        let (file_path, line) = if let Some((p, s, _)) =
            source::resolve_def_location(&db, &project_root, symbol_id, &symbol_str)
        {
            (p, format!("{}", s + 1))
        } else {
            let fp = resolve_file_path(&db, &symbol_str, doc_path.as_deref());
            let l = match start_line {
                Some(sl) => format!("{}", sl + 1),
                None => "?".to_string(),
            };
            (fp, l)
        };

        results.push((file_path, line, kind_display, symbol_name));
    }

    let results = output::limit_and_warn(results, limit, "results");

    // Merge prefill (qualified results) with combined query results
    let final_results = if !resolved_symbols.is_empty() {
        let prefill = build_symbol_results(&db, &project_root, resolved_symbols.clone());
        let prefill = output::limit_and_warn(prefill, limit, "results");
        let seen: std::collections::HashSet<(String, String)> = prefill
            .iter()
            .map(|(p, l, _, _)| (p.clone(), l.clone()))
            .collect();
        let mut merged = prefill;
        for r in results {
            if !seen.contains(&(r.0.clone(), r.1.clone())) {
                merged.push(r);
            }
        }
        merged.into_iter().take(limit).collect()
    } else {
        results
    };

    print_formatted_results(final_results, names_only, paths_only);
    Ok(())
}

fn build_symbol_results(
    db: &rusqlite::Connection,
    project_root: &std::path::Path,
    symbols: Vec<(i64, String, Option<String>)>,
) -> Vec<(String, String, String, String)> {
    symbols
        .into_iter()
        .map(|(id, sym, _)| {
            let kind = symbols::infer_kind(&sym).to_string();
            let name = symbols::extract_leaf_name(&sym);
            if let Some((path, start_line, _)) =
                source::resolve_def_location(db, project_root, id, &sym)
            {
                (path, format!("{}", start_line + 1), kind, name)
            } else {
                let fp = resolve_file_path(db, &sym, None);
                (fp, "?".to_string(), kind, name)
            }
        })
        .collect()
}

fn print_results(
    db: &rusqlite::Connection,
    project_root: &std::path::Path,
    results: Vec<(i64, String, Option<String>)>,
    names_only: bool,
    paths_only: bool,
) {
    let formatted = build_symbol_results(db, project_root, results);
    print_formatted_results(formatted, names_only, paths_only);
}

fn print_formatted_results(
    results: Vec<(String, String, String, String)>,
    names_only: bool,
    paths_only: bool,
) {
    if paths_only {
        let mut unique_paths: Vec<String> = results
            .into_iter()
            .filter_map(|(p, _, _, _)| if p != "?" { Some(p) } else { None })
            .collect::<std::collections::HashSet<_>>()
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
