use rusqlite::Connection;
use std::path::Path;

use crate::paths;
use crate::sql;
use crate::symbols;

type FileSymbolRow = (i64, String, Option<String>, Option<i64>, Option<i64>);
type DepSymbolRow = (i64, String, Option<String>, Option<String>, Option<i64>);

pub fn resolve_symbol(
    conn: &Connection,
    name: &str,
    kind_filter: Option<&str>,
    limit: Option<usize>,
    path_scope: Option<&str>,
) -> anyhow::Result<Vec<(i64, String, Option<String>)>> {
    let (qualifier_parts, leaf) = symbols::parse_qualified_name(name);
    let search_name = if !qualifier_parts.is_empty() {
        &leaf
    } else {
        name
    };
    let escaped = sql::escape_like(search_name);
    let (path_clause, path_params) = paths::path_filter_sql(conn, path_scope, "d")?;
    let kind_clause = if let Some(kf) = kind_filter {
        symbols::kind_sql_clause(kf).to_string()
    } else {
        String::new()
    };
    let like_patterns = symbols::symbol_like_patterns(search_name);
    let like_clause: Vec<String> = like_patterns
        .iter()
        .map(|_| "gs.symbol LIKE ? ESCAPE '\\'".to_string())
        .collect();
    let like_clause = like_clause.join(" OR ");

    let (limit_clause, limit_param) = if let Some(lim) = limit {
        if qualifier_parts.is_empty() {
            ("LIMIT ?".to_string(), vec![lim as i64])
        } else {
            let capped = (lim * 50).min(5000);
            ("LIMIT ?".to_string(), vec![capped as i64])
        }
    } else {
        (String::new(), vec![])
    };

    let mut results = Vec::new();

    if path_scope.is_some() {
        let sql_query = format!(
            "SELECT DISTINCT gs.id, gs.symbol, gs.display_name
             FROM global_symbols gs
             LEFT JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
             LEFT JOIN documents d ON der.document_id = d.id
             WHERE ({}){}{}
             {}",
            like_clause, path_clause, kind_clause, limit_clause
        );
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        for p in &like_patterns {
            params.push(Box::new(p.clone()));
        }
        for p in &path_params {
            params.push(Box::new(p.clone()));
        }
        for p in &limit_param {
            params.push(Box::new(*p));
        }
        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|p| p.as_ref()).collect();
        let rows = sql::query_all(conn, &sql_query, &param_refs)?;
        for row in rows {
            if row.len() >= 3 {
                if let (Some(id), Some(sym)) =
                    (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
                {
                    let display = sql::value_to_string(&row[2]);
                    results.push((id, sym, display));
                }
            }
        }

        if results.is_empty() {
            let sql_query = format!(
                "SELECT DISTINCT gs.id, gs.symbol, gs.display_name
                 FROM global_symbols gs
                 LEFT JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
                 LEFT JOIN documents d ON der.document_id = d.id
                 WHERE gs.symbol LIKE ? ESCAPE '\\'{path_clause}{kind_clause}
                 {limit_clause}"
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                vec![Box::new(format!("%{}%", escaped))];
            for p in &path_params {
                params.push(Box::new(p.clone()));
            }
            for p in &limit_param {
                params.push(Box::new(*p));
            }
            let param_refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|p| p.as_ref()).collect();
            let rows = sql::query_all(conn, &sql_query, &param_refs)?;
            for row in rows {
                if row.len() >= 3 {
                    if let (Some(id), Some(sym)) =
                        (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
                    {
                        let sym_name = sym.split('/').next_back().unwrap_or("");
                        let leaf_name = symbols::extract_leaf_name(&sym);
                        if sym_name.contains(search_name) || leaf_name.contains(search_name) {
                            let display = sql::value_to_string(&row[2]);
                            results.push((id, sym, display));
                        }
                    }
                }
            }
        }
    } else {
        let bare_like: Vec<String> = like_patterns
            .iter()
            .map(|_| "symbol LIKE ? ESCAPE '\\'".to_string())
            .collect();
        let bare_like = bare_like.join(" OR ");
        let kind_clause_no_prefix = kind_clause.replace("gs.", "");
        let sql_query = format!(
            "SELECT id, symbol, display_name FROM global_symbols
             WHERE ({}){}
             {}",
            bare_like, kind_clause_no_prefix, limit_clause
        );
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        for p in &like_patterns {
            params.push(Box::new(p.clone()));
        }
        for p in &limit_param {
            params.push(Box::new(*p));
        }
        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            params.iter().map(|p| p.as_ref()).collect();
        let rows = sql::query_all(conn, &sql_query, &param_refs)?;
        for row in rows {
            if row.len() >= 3 {
                if let (Some(id), Some(sym)) =
                    (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
                {
                    let display = sql::value_to_string(&row[2]);
                    results.push((id, sym, display));
                }
            }
        }

        if results.is_empty() {
            let sql_query = format!(
                "SELECT id, symbol, display_name FROM global_symbols
                 WHERE symbol LIKE ? ESCAPE '\\'{kind_clause_no_prefix} {limit_clause}"
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                vec![Box::new(format!("%{}%", escaped))];
            for p in &limit_param {
                params.push(Box::new(*p));
            }
            let param_refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|p| p.as_ref()).collect();
            let rows = sql::query_all(conn, &sql_query, &param_refs)?;
            for row in rows {
                if row.len() >= 3 {
                    if let (Some(id), Some(sym)) =
                        (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
                    {
                        let sym_name = sym.split('/').next_back().unwrap_or("");
                        let leaf_name = symbols::extract_leaf_name(&sym);
                        if sym_name.contains(search_name) || leaf_name.contains(search_name) {
                            let display = sql::value_to_string(&row[2]);
                            results.push((id, sym, display));
                        }
                    }
                }
            }
        }
    }

    if !qualifier_parts.is_empty() {
        results.retain(|(_, sym, _)| {
            symbols::symbol_matches_qualifier(sym, &qualifier_parts, &leaf)
                && !symbols::is_parameter_symbol(sym)
        });
        if let Some(lim) = limit {
            results.truncate(lim);
        }
    }

    Ok(results)
}

pub fn resolve_file(
    conn: &Connection,
    file_pattern: &str,
    path_scope: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    let pattern = file_pattern.trim();
    if pattern.is_empty() {
        return Ok(Vec::new());
    }

    let escaped = sql::escape_like(pattern);
    let basename = Path::new(pattern)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(pattern);
    let escaped_basename = sql::escape_like(basename);

    let mut candidates = Vec::new();

    let rows = sql::query_all(
        conn,
        "SELECT relative_path FROM documents WHERE relative_path = ?",
        &[&pattern as &dyn rusqlite::types::ToSql],
    )?;
    for row in rows {
        if !row.is_empty() {
            if let Some(path) = sql::value_to_string(&row[0]) {
                candidates.push(path);
            }
        }
    }

    if pattern.contains('/') {
        let rows = sql::query_all(
            conn,
            "SELECT relative_path FROM documents
             WHERE relative_path LIKE ? ESCAPE '\\'
                OR relative_path LIKE ? ESCAPE '\\'
             ORDER BY relative_path",
            &[
                &format!("%/{}", escaped) as &dyn rusqlite::types::ToSql,
                &format!("%{}", escaped) as &dyn rusqlite::types::ToSql,
            ],
        )?;
        for row in rows {
            if !row.is_empty() {
                if let Some(path) = sql::value_to_string(&row[0]) {
                    candidates.push(path);
                }
            }
        }
    } else if pattern.contains('.') {
        let rows = sql::query_all(
            conn,
            "SELECT relative_path FROM documents
             WHERE relative_path = ?
                OR relative_path LIKE ? ESCAPE '\\'
             ORDER BY relative_path",
            &[
                &pattern.to_string() as &dyn rusqlite::types::ToSql,
                &format!("%/{}", escaped_basename) as &dyn rusqlite::types::ToSql,
            ],
        )?;
        for row in rows {
            if !row.is_empty() {
                if let Some(path) = sql::value_to_string(&row[0]) {
                    candidates.push(path);
                }
            }
        }
    } else {
        let extensions = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "py"];
        for ext in &extensions {
            let rows = sql::query_all(
                conn,
                "SELECT relative_path FROM documents
                 WHERE relative_path LIKE ? ESCAPE '\\'",
                &[&format!("%/{}.{}", escaped_basename, ext) as &dyn rusqlite::types::ToSql],
            )?;
            for row in rows {
                if !row.is_empty() {
                    if let Some(path) = sql::value_to_string(&row[0]) {
                        candidates.push(path);
                    }
                }
            }
        }
        let rows = sql::query_all(
            conn,
            "SELECT relative_path FROM documents WHERE relative_path LIKE ? ESCAPE '\\'",
            &[&format!("%{}%", escaped) as &dyn rusqlite::types::ToSql],
        )?;
        for row in rows {
            if !row.is_empty() {
                if let Some(path) = sql::value_to_string(&row[0]) {
                    let stem = Path::new(&path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    if stem == pattern {
                        candidates.push(path);
                    }
                }
            }
        }
    }

    if candidates.is_empty() {
        let rows = sql::query_all(
            conn,
            "SELECT relative_path FROM documents WHERE relative_path LIKE ? ESCAPE '\\' ORDER BY relative_path",
            &[&format!("%{}%", escaped) as &dyn rusqlite::types::ToSql],
        )?;
        for row in rows {
            if !row.is_empty() {
                if let Some(path) = sql::value_to_string(&row[0]) {
                    candidates.push(path);
                }
            }
        }
    }

    candidates.sort();
    candidates.dedup();

    if let Some(scope) = path_scope {
        candidates.retain(|path| paths::path_in_scope(path, Some(scope)));
    }

    Ok(candidates)
}

pub fn get_file_symbols(
    conn: &Connection,
    relative_path: &str,
    limit: Option<usize>,
) -> anyhow::Result<Vec<FileSymbolRow>> {
    let limit_clause = if let Some(lim) = limit {
        format!("LIMIT {}", lim)
    } else {
        String::new()
    };
    let sql_query = format!(
        "SELECT gs.id, gs.symbol, gs.display_name, der.start_line, der.end_line
         FROM global_symbols gs
         JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
         JOIN documents d ON der.document_id = d.id
         WHERE d.relative_path = ?
         ORDER BY der.start_line
         {}",
        limit_clause
    );
    let rows = sql::query_all(
        conn,
        &sql_query,
        &[&relative_path.to_string() as &dyn rusqlite::types::ToSql],
    )?;
    let mut results = Vec::new();
    for row in rows {
        if row.len() >= 5 {
            if let (Some(id), Some(sym)) =
                (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
            {
                let display = sql::value_to_string(&row[2]);
                let start = sql::value_to_i64(&row[3]);
                let end = sql::value_to_i64(&row[4]);
                results.push((id, sym, display, start, end));
            }
        }
    }
    Ok(results)
}

pub fn get_importer_paths(
    conn: &Connection,
    symbol_ids: &[i64],
    exclude_path: &str,
    limit: Option<usize>,
) -> anyhow::Result<Vec<String>> {
    if symbol_ids.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders: Vec<String> = symbol_ids.iter().map(|_| "?".to_string()).collect();
    let placeholders = placeholders.join(",");
    let limit_clause = if let Some(lim) = limit {
        format!("LIMIT {}", lim)
    } else {
        String::new()
    };
    let sql_query = format!(
        "SELECT DISTINCT d.relative_path
         FROM mentions m
         JOIN chunks c ON m.chunk_id = c.id
         JOIN documents d ON c.document_id = d.id
         WHERE m.symbol_id IN ({}) AND m.role != 1 AND d.relative_path != ?
         ORDER BY d.relative_path
         {}",
        placeholders, limit_clause
    );
    let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    for id in symbol_ids {
        params.push(Box::new(*id));
    }
    params.push(Box::new(exclude_path.to_string()));
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
    let rows = sql::query_all(conn, &sql_query, &param_refs)?;
    let mut results = Vec::new();
    for row in rows {
        if !row.is_empty() {
            if let Some(path) = sql::value_to_string(&row[0]) {
                results.push(path);
            }
        }
    }
    Ok(results)
}

pub fn get_members(
    conn: &Connection,
    symbol_id: i64,
) -> anyhow::Result<Vec<FileSymbolRow>> {
    let row = sql::query_one(
        conn,
        "SELECT symbol FROM global_symbols WHERE id = ?",
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )?;
    let parent_symbol = match row {
        Some(r) if !r.is_empty() => match sql::value_to_string(&r[0]) {
            Some(s) => s,
            None => return Ok(Vec::new()),
        },
        _ => return Ok(Vec::new()),
    };
    let escaped_parent = sql::escape_like(&parent_symbol);

    let sql_query = "SELECT gs.id, gs.symbol, gs.display_name, der.start_line, der.end_line
         FROM global_symbols gs
         LEFT JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
         WHERE gs.symbol LIKE ? ESCAPE '\\' AND gs.symbol != ?
         ORDER BY der.start_line, gs.symbol
         LIMIT 500";
    let rows = sql::query_all(
        conn,
        sql_query,
        &[
            &format!("{}%", escaped_parent) as &dyn rusqlite::types::ToSql,
            &parent_symbol as &dyn rusqlite::types::ToSql,
        ],
    )?;
    let mut results = Vec::new();
    for row in rows {
        if row.len() >= 5 {
            if let (Some(id), Some(sym)) =
                (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
            {
                if is_direct_member(&parent_symbol, &sym) {
                    let display = sql::value_to_string(&row[2]);
                    let start = sql::value_to_i64(&row[3]);
                    let end = sql::value_to_i64(&row[4]);
                    results.push((id, sym, display, start, end));
                }
            }
        }
    }
    Ok(results)
}

fn is_direct_member(parent_symbol: &str, member_symbol: &str) -> bool {
    if !member_symbol.starts_with(parent_symbol) {
        return false;
    }
    let suffix = &member_symbol[parent_symbol.len()..];
    if suffix.is_empty() {
        return false;
    }
    if suffix.starts_with("typeLiteral") {
        let re = regex::Regex::new(r"typeLiteral\d+:[^#]+\.").unwrap();
        return re.is_match(suffix);
    }
    let re = regex::Regex::new(r"^[^#]+#$").unwrap();
    if re.is_match(suffix) {
        return true;
    }
    let head = suffix.split("().").next().unwrap_or(suffix);
    !head.contains('#')
}

pub fn get_def_location(conn: &Connection, symbol_id: i64) -> Option<(String, i64, i64)> {
    let sql_query = "SELECT d.relative_path, der.start_line, der.end_line
         FROM defn_enclosing_ranges der
         JOIN documents d ON der.document_id = d.id
         WHERE der.symbol_id = ?";
    let row = sql::query_one(
        conn,
        sql_query,
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )
    .ok()??;
    if row.len() < 3 {
        return None;
    }
    let path = sql::value_to_string(&row[0])?;
    let start = sql::value_to_i64(&row[1])?;
    let end = sql::value_to_i64(&row[2])?;
    Some((path, start, end))
}

#[allow(dead_code)]
pub fn get_symbol_location_from_mentions(
    conn: &Connection,
    symbol_id: i64,
) -> Option<(String, i64)> {
    let sql_query = "SELECT d.relative_path, c.start_line
         FROM mentions m
         JOIN chunks c ON m.chunk_id = c.id
         JOIN documents d ON c.document_id = d.id
         WHERE m.symbol_id = ? AND m.role = 0
         LIMIT 1";
    let row = sql::query_one(
        conn,
        sql_query,
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )
    .ok()??;
    if row.len() < 2 {
        return None;
    }
    let path = sql::value_to_string(&row[0])?;
    let line = sql::value_to_i64(&row[1])?;
    Some((path, line))
}

pub fn resolve_document_path(conn: &Connection, symbol_str: &str) -> Option<String> {
    let extracted = symbols::extract_file_path_from_symbol(symbol_str)?;

    let rows = sql::query_all(
        conn,
        "SELECT relative_path FROM documents WHERE relative_path = ?",
        &[&extracted as &dyn rusqlite::types::ToSql],
    )
    .ok()?;
    if !rows.is_empty() && !rows[0].is_empty() {
        if let Some(path) = sql::value_to_string(&rows[0][0]) {
            return Some(path);
        }
    }

    let basename = Path::new(&extracted)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&extracted);
    let escaped_basename = sql::escape_like(basename);
    let rows = sql::query_all(
        conn,
        "SELECT relative_path FROM documents WHERE relative_path LIKE ? ESCAPE '\\'",
        &[&format!("%{}", escaped_basename) as &dyn rusqlite::types::ToSql],
    )
    .ok()?;
    if rows.is_empty() {
        return Some(extracted);
    }

    let suffix_matches: Vec<String> = rows
        .iter()
        .filter_map(|r| {
            if !r.is_empty() {
                sql::value_to_string(&r[0])
            } else {
                None
            }
        })
        .filter(|p| p.ends_with(&extracted))
        .collect();
    if suffix_matches.len() == 1 {
        return Some(suffix_matches[0].clone());
    }
    let all_paths: Vec<String> = rows
        .iter()
        .filter_map(|r| {
            if !r.is_empty() {
                sql::value_to_string(&r[0])
            } else {
                None
            }
        })
        .collect();
    if all_paths.len() == 1 {
        return Some(all_paths[0].clone());
    }
    if !suffix_matches.is_empty() {
        Some(suffix_matches[0].clone())
    } else {
        all_paths.first().cloned()
    }
}

pub fn get_symbol_by_id(conn: &Connection, symbol_id: i64) -> anyhow::Result<Option<String>> {
    let row = sql::query_one(
        conn,
        "SELECT symbol FROM global_symbols WHERE id = ?",
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )?;
    Ok(row.and_then(|r| {
        if !r.is_empty() {
            sql::value_to_string(&r[0])
        } else {
            None
        }
    }))
}

pub fn symbol_external_ref_count(conn: &Connection, symbol_id: i64) -> usize {
    let def_row = sql::query_one(
        conn,
        "SELECT document_id FROM defn_enclosing_ranges WHERE symbol_id = ? LIMIT 1",
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )
    .ok()
    .flatten();
    let exclude_doc = def_row
        .and_then(|r| {
            if !r.is_empty() {
                sql::value_to_i64(&r[0])
            } else {
                None
            }
        })
        .unwrap_or(-1);

    let sql_query = "SELECT COUNT(DISTINCT c.document_id) as cnt
         FROM mentions m
         JOIN chunks c ON m.chunk_id = c.id
         WHERE m.symbol_id = ? AND m.role != 1 AND c.document_id != ?";
    let row = sql::query_one(
        conn,
        sql_query,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &exclude_doc as &dyn rusqlite::types::ToSql,
        ],
    )
    .ok()
    .flatten();
    row.and_then(|r| {
        if !r.is_empty() {
            sql::value_to_i64(&r[0])
        } else {
            None
        }
    })
    .map(|c| c as usize)
    .unwrap_or(0)
}

pub fn get_deps_for_symbol(
    conn: &Connection,
    symbol_id: i64,
    limit: Option<usize>,
) -> anyhow::Result<Vec<DepSymbolRow>> {
    let limit_clause = limit.map(|l| format!("LIMIT {}", l)).unwrap_or_default();

    // First get the definition range for this symbol
    let def_range = sql::query_all(
        conn,
        "SELECT document_id, start_line, end_line FROM defn_enclosing_ranges WHERE symbol_id = ? LIMIT 1",
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )?;

    if def_range.is_empty() {
        return Ok(Vec::new());
    }

    let doc_id = sql::value_to_i64(&def_range[0][0]).unwrap_or(0);
    let start_line = sql::value_to_i64(&def_range[0][1]).unwrap_or(0);
    let end_line = sql::value_to_i64(&def_range[0][2]).unwrap_or(0);

    let sql_query = format!(
        "SELECT DISTINCT gs.id, gs.symbol, gs.display_name, def_d.relative_path, def_der.start_line
         FROM mentions m
         JOIN chunks c ON m.chunk_id = c.id
         JOIN global_symbols gs ON m.symbol_id = gs.id
         LEFT JOIN defn_enclosing_ranges def_der ON def_der.symbol_id = gs.id
         LEFT JOIN documents def_d ON def_der.document_id = def_d.id
         WHERE c.document_id = ?
           AND c.start_line <= ?
           AND c.end_line >= ?
           AND m.role != 1
           AND gs.id != ?
         ORDER BY gs.symbol
         {}",
        limit_clause
    );

    let rows = sql::query_all(
        conn,
        &sql_query,
        &[
            &doc_id as &dyn rusqlite::types::ToSql,
            &end_line as &dyn rusqlite::types::ToSql,
            &start_line as &dyn rusqlite::types::ToSql,
            &symbol_id as &dyn rusqlite::types::ToSql,
        ],
    )?;

    let mut results = Vec::new();
    for row in rows {
        if row.len() >= 5 {
            if let (Some(id), Some(sym)) =
                (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
            {
                let display = sql::value_to_string(&row[2]);
                let path = sql::value_to_string(&row[3]);
                let line = sql::value_to_i64(&row[4]);
                results.push((id, sym, display, path, line));
            }
        }
    }
    Ok(results)
}

pub fn get_deps_for_file(
    conn: &Connection,
    file_path: &str,
    limit: Option<usize>,
) -> anyhow::Result<Vec<DepSymbolRow>> {
    let limit_clause = limit.map(|l| format!("LIMIT {}", l)).unwrap_or_default();

    let sql_query = format!(
        "SELECT DISTINCT gs.id, gs.symbol, gs.display_name, def_d.relative_path, def_der.start_line
         FROM mentions m
         JOIN chunks c ON m.chunk_id = c.id
         JOIN global_symbols gs ON m.symbol_id = gs.id
         LEFT JOIN defn_enclosing_ranges def_der ON def_der.symbol_id = gs.id
         LEFT JOIN documents def_d ON def_der.document_id = def_d.id
         WHERE c.document_id IN (
               SELECT id FROM documents WHERE relative_path = ?
           )
           AND m.role != 1
           AND gs.id NOT IN (
               SELECT der2.symbol_id FROM defn_enclosing_ranges der2
               WHERE der2.document_id = c.document_id
           )
         ORDER BY gs.symbol
         {}",
        limit_clause
    );

    let rows = sql::query_all(
        conn,
        &sql_query,
        &[&file_path as &dyn rusqlite::types::ToSql],
    )?;

    let mut results = Vec::new();
    for row in rows {
        if row.len() >= 5 {
            if let (Some(id), Some(sym)) =
                (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
            {
                let display = sql::value_to_string(&row[2]);
                let path = sql::value_to_string(&row[3]);
                let line = sql::value_to_i64(&row[4]);
                results.push((id, sym, display, path, line));
            }
        }
    }
    Ok(results)
}
