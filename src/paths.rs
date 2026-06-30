// Path scope helpers for --path filtering

use std::path::Path;

use crate::sql;

#[allow(dead_code)]
pub fn normalize_path_scope(
    path_arg: Option<&str>,
    project_root: &Path,
) -> anyhow::Result<Option<String>> {
    let path_arg = match path_arg {
        Some(p) if !p.is_empty() => p,
        _ => return Ok(None),
    };
    let root = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let candidate = {
        let p = Path::new(path_arg);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };
    let candidate = candidate.canonicalize().unwrap_or(candidate);
    let rel = candidate
        .strip_prefix(&root)
        .map_err(|_| anyhow::anyhow!("--path escapes project root: {}", path_arg))?;
    let text = rel.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        Ok(Some(".".to_string()))
    } else {
        Ok(Some(text))
    }
}

pub fn path_in_scope(relative_path: &str, scope: Option<&str>) -> bool {
    let scope = match scope {
        Some(s) if !s.is_empty() => s,
        _ => return true,
    };
    if relative_path == scope {
        return true;
    }
    let prefix = scope.trim_end_matches('/');
    relative_path.starts_with(&format!("{}/", prefix))
}

pub fn path_filter_sql(
    conn: &rusqlite::Connection,
    scope: Option<&str>,
    doc_alias: &str,
) -> rusqlite::Result<(String, Vec<String>)> {
    let scope = match scope {
        Some(s) if !s.is_empty() => s,
        _ => return Ok((String::new(), vec![])),
    };

    let col = format!("{}.relative_path", doc_alias);
    let row = sql::query_one(
        conn,
        "SELECT 1 FROM documents WHERE relative_path = ? LIMIT 1",
        &[&scope as &dyn rusqlite::types::ToSql],
    )?;
    if row.is_some() {
        return Ok((format!(" AND {} = ?", col), vec![scope.to_string()]));
    }

    let escaped = sql::escape_like(scope.trim_end_matches('/'));
    Ok((
        format!(" AND ({} = ? OR {} LIKE ? ESCAPE '\\')", col, col),
        vec![scope.to_string(), format!("{}/%", escaped)],
    ))
}

pub fn path_filter_sql_any(
    conn: &rusqlite::Connection,
    scope: Option<&str>,
    doc_aliases: &[&str],
) -> rusqlite::Result<(String, Vec<String>)> {
    let scope = match scope {
        Some(s) if !s.is_empty() => s,
        _ => return Ok((String::new(), vec![])),
    };

    let mut parts: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();
    for alias in doc_aliases {
        let (clause, clause_params) = path_filter_sql(conn, Some(scope), alias)?;
        if clause.is_empty() {
            continue;
        }
        let trimmed = clause.strip_prefix(" AND ").unwrap_or(&clause).trim();
        parts.push(trimmed.to_string());
        params.extend(clause_params);
    }
    if parts.is_empty() {
        return Ok((String::new(), vec![]));
    }
    if parts.len() == 1 {
        return Ok((format!(" AND {}", parts[0]), params));
    }
    Ok((format!(" AND ({})", parts.join(" OR ")), params))
}

pub fn list_indexed_paths_in_scope(
    conn: &rusqlite::Connection,
    scope: &str,
) -> rusqlite::Result<Vec<String>> {
    let (clause, params) = path_filter_sql(conn, Some(scope), "d")?;
    if clause.is_empty() {
        return Ok(vec![]);
    }
    let sql = format!(
        "SELECT d.relative_path FROM documents d WHERE 1=1{} ORDER BY d.relative_path",
        clause
    );
    let param_refs: Vec<&dyn rusqlite::types::ToSql> = params
        .iter()
        .map(|p| p as &dyn rusqlite::types::ToSql)
        .collect();
    let rows = sql::query_all(conn, &sql, &param_refs)?;
    Ok(rows
        .iter()
        .filter_map(|row| row.first().and_then(sql::value_to_string))
        .collect())
}
