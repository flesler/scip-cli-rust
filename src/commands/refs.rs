use anyhow::Result;
use std::collections::HashMap;

use crate::output;
use crate::paths;
use crate::queries;
use crate::session;
use crate::source;
use crate::symbols;

type DocChunkMap = HashMap<i64, (String, Vec<(i64, Option<i64>, Option<i64>)>)>;

fn leaf_appears_on_line(leaf: &str, line: &str) -> bool {
    if leaf.is_empty() {
        return false;
    }
    let is_word_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == '`';
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut search_from = 0;
    while let Some(pos) = line[search_from..].find(leaf) {
        let abs_pos = search_from + pos;
        let before_ok = if abs_pos == 0 {
            true
        } else {
            let before_char = chars
                .iter()
                .rev()
                .find(|(idx, _)| *idx < abs_pos)
                .map(|(_, c)| *c);
            before_char.is_none_or(|c| !is_word_char(c))
        };
        let after_pos = abs_pos + leaf.len();
        let after_ok = if after_pos >= line.len() {
            true
        } else {
            let after_char = chars
                .iter()
                .find(|(idx, _)| *idx >= after_pos)
                .map(|(_, c)| *c);
            after_char.is_none_or(|c| !is_word_char(c))
        };
        if before_ok && after_ok {
            return true;
        }
        search_from = abs_pos + 1;
    }
    false
}

fn refs_from_chunk_groups(
    by_doc: &DocChunkMap,
    project_root: &std::path::Path,
    leaf: &str,
) -> Vec<(String, i64)> {
    let mut results = Vec::new();

    for (rel_path, chunks_list) in by_doc.values() {
        if chunks_list.is_empty() {
            continue;
        }

        let min_line = chunks_list
            .iter()
            .filter_map(|(_, s, _)| *s)
            .min()
            .unwrap_or(0);
        let max_line = chunks_list
            .iter()
            .filter_map(|(_, _, e)| *e)
            .max()
            .unwrap_or(0);
        let all_single_line = chunks_list
            .iter()
            .filter_map(|(_, s, e)| Some(((*s)?, (*e)?)))
            .all(|(s, e)| s == e);

        if all_single_line {
            for (_chunk_id, start_line, _end_line) in chunks_list {
                if let Some(sl) = start_line {
                    results.push((rel_path.clone(), sl + 1));
                }
            }
            continue;
        }

        let lines = source::read_source_lines(
            project_root,
            rel_path,
            Some(min_line as usize),
            Some(max_line as usize),
        );
        if lines.is_none() {
            for (_chunk_id, start_line, _end_line) in chunks_list {
                if let Some(sl) = start_line {
                    results.push((rel_path.clone(), sl + 1));
                }
            }
            continue;
        }

        let lines = lines.unwrap();
        for (_chunk_id, start_line, end_line) in chunks_list {
            if start_line.is_none() {
                continue;
            }
            let start_line = start_line.unwrap();
            let end_line = end_line.unwrap_or(start_line);
            let offset = min_line;
            let mut found = false;

            for line_idx in (start_line - offset)..=(end_line - offset).min(lines.len() as i64 - 1)
            {
                if line_idx >= 0
                    && (line_idx as usize) < lines.len()
                    && leaf_appears_on_line(leaf, &lines[line_idx as usize])
                {
                    results.push((rel_path.clone(), line_idx + offset + 1));
                    found = true;
                    break;
                }
            }
            if !found {
                results.push((rel_path.clone(), start_line + 1));
            }
        }
    }

    results
}

pub fn get_exact_refs(
    db: &rusqlite::Connection,
    symbol_id: i64,
    project_root: &std::path::Path,
    max_refs: usize,
    path_scope: Option<&str>,
) -> Result<Vec<(String, i64)>> {
    let sym_row = queries::get_symbol_by_id(db, symbol_id)?;
    if sym_row.is_none() {
        return Ok(Vec::new());
    }
    let symbol_str = sym_row.unwrap();
    let leaf = symbols::extract_leaf_name(&symbol_str);
    let (path_clause, path_params) = paths::path_filter_sql(db, path_scope, "d")?;

    let batch_size = (max_refs * 3).max(20);
    let mut sql_offset = 0;
    let mut seen = std::collections::HashSet::new();
    let mut results = Vec::new();

    loop {
        let sql = format!(
            "SELECT c.id, c.document_id, c.start_line, c.end_line, d.relative_path
             FROM mentions m
             JOIN chunks c ON m.chunk_id = c.id
             JOIN documents d ON c.document_id = d.id
             WHERE m.symbol_id = ? AND m.role != 1{}
             ORDER BY d.relative_path, c.start_line
             LIMIT ? OFFSET ?",
            path_clause
        );

        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = vec![Box::new(symbol_id)];
        for p in &path_params {
            params.push(Box::new(p.clone()));
        }
        params.push(Box::new(batch_size as i64));
        params.push(Box::new(sql_offset as i64));

        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|p| p.as_ref()).collect();
        let rows = crate::sql::query_all(db, &sql, &param_refs)?;

        if rows.is_empty() {
            break;
        }

        sql_offset += rows.len();
        let mut by_doc: DocChunkMap = HashMap::new();
        for row in &rows {
            if row.len() >= 5 {
                let chunk_id = crate::sql::value_to_i64(&row[0]).unwrap_or(0);
                let doc_id = crate::sql::value_to_i64(&row[1]).unwrap_or(0);
                let start_line = crate::sql::value_to_i64(&row[2]);
                let end_line = crate::sql::value_to_i64(&row[3]);
                let rel_path = crate::sql::value_to_string(&row[4]).unwrap_or_default();

                by_doc
                    .entry(doc_id)
                    .or_insert_with(|| (rel_path, Vec::new()))
                    .1
                    .push((chunk_id, start_line, end_line));
            }
        }

        let mut batch_refs = refs_from_chunk_groups(&by_doc, project_root, &leaf);
        batch_refs.sort();
        for ref_pair in batch_refs {
            if seen.contains(&ref_pair) {
                continue;
            }
            seen.insert(ref_pair.clone());
            results.push(ref_pair);
            if results.len() > max_refs {
                break;
            }
        }

        if results.len() > max_refs || rows.len() < batch_size {
            break;
        }
    }

    Ok(output::limit_and_warn(results, max_refs, "references"))
}

pub fn main(
    symbol: Vec<String>,
    limit: usize,
    path: Option<String>,
    paths_only: bool,
) -> Result<()> {
    let (db, project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let mut groups = Vec::new();
    for query_name in &symbol {
        let symbols = queries::resolve_symbol(&db, query_name, None, Some(limit + 1), path_scope)?;
        if symbols.is_empty() {
            eprintln!("Symbol '{}' not found", query_name);
            continue;
        }
        let trimmed = output::limit_and_warn(symbols, limit, "symbols");
        output::warn_ambiguous_refs(query_name, &trimmed, &db);
        groups.push((query_name.clone(), trimmed));
    }

    let mut all_refs = Vec::new();
    for (query_name, symbols) in &groups {
        for (symbol_id, symbol_str, _display_name) in symbols {
            let refs = get_exact_refs(&db, *symbol_id, &project_root, limit, path_scope)?;
            if !refs.is_empty() {
                let label = output::symbol_output_label(query_name, symbol_str, symbols.len());
                all_refs.push((label, refs));
            }
        }
    }

    if all_refs.is_empty() {
        let names = symbol
            .iter()
            .map(|s| format!("'{}'", s))
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::bail!("No references found for {}", names);
    }

    if paths_only {
        let mut unique_paths: Vec<String> = all_refs
            .iter()
            .flat_map(|(_, refs)| refs.iter().map(|(p, _)| p.clone()))
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        unique_paths.sort();
        for path in unique_paths {
            if paths::path_in_scope(&path, path_scope) {
                println!("{}", path);
            }
        }
        return Ok(());
    }

    let show_headers = all_refs.len() > 1;
    for (label, refs) in &all_refs {
        output::maybe_print_symbol_header(label, show_headers);
        let mut seen = std::collections::HashSet::new();
        for (path, line) in refs {
            let key = (path.clone(), *line);
            if !seen.contains(&key) && paths::path_in_scope(path, path_scope) {
                seen.insert(key);
                println!("{}:{}", path, line);
            }
        }
    }

    Ok(())
}
