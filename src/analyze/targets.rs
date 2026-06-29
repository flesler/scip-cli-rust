// Resolve analyze CLI targets to project, directory, file, or symbol

use std::path::{Path, PathBuf};

use crate::paths::{list_indexed_paths_in_scope, path_in_scope};
use crate::queries::resolve_file;
use crate::sql;

pub const MAX_DIR_FILES: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalyzeKind {
    Dir,
    File,
    Symbol,
}

#[derive(Debug, Clone)]
pub struct AnalyzeTarget {
    pub kind: AnalyzeKind,
    pub scope: Option<String>,
    pub symbol_name: Option<String>,
}

fn filesystem_dir_scope(target: &str, project_root: &Path) -> Option<String> {
    let root = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    for raw in [target, target.trim_end_matches(['/', '\\'])] {
        let candidate = if Path::new(raw).is_absolute() {
            PathBuf::from(raw)
        } else {
            root.join(raw)
        };
        if let Ok(resolved) = candidate.canonicalize() {
            if resolved.is_dir() {
                if let Ok(rel) = resolved.strip_prefix(&root) {
                    return Some(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    None
}

fn indexed_dir_scope(conn: &rusqlite::Connection, target: &str) -> Option<String> {
    let norm = target
        .replace('\\', "/")
        .trim()
        .trim_end_matches('/')
        .to_string();
    if norm.is_empty() {
        return None;
    }
    let row = sql::query_one(
        conn,
        "SELECT 1 FROM documents WHERE relative_path = ? LIMIT 1",
        &[&norm as &dyn rusqlite::types::ToSql],
    )
    .ok()
    .flatten();
    if row.is_some() {
        return None;
    }
    let escaped = sql::escape_like(&norm);
    let rows = sql::query_all(
        conn,
        r#"
        SELECT relative_path FROM documents
        WHERE relative_path LIKE ? ESCAPE '\'
        ORDER BY relative_path
        LIMIT 1
        "#,
        &[&format!("{}/%", escaped) as &dyn rusqlite::types::ToSql],
    )
    .ok()?;
    if !rows.is_empty() {
        Some(norm)
    } else {
        None
    }
}

pub fn resolve_analyze_target(
    conn: &rusqlite::Connection,
    target: &str,
    project_root: &Path,
    path_scope: Option<&str>,
) -> anyhow::Result<AnalyzeTarget> {
    let stripped = target.trim();
    if stripped.is_empty() {
        anyhow::bail!("analyze target cannot be empty");
    }

    let mut dir_scope = filesystem_dir_scope(stripped, project_root);
    if dir_scope.is_none() {
        dir_scope = indexed_dir_scope(conn, stripped);
    }
    if let Some(ref scope) = dir_scope {
        if let Some(path_scope) = path_scope {
            if !path_in_scope(scope, Some(path_scope)) {
                anyhow::bail!("target {:?} is outside --path {:?}", target, path_scope);
            }
        }
        return Ok(AnalyzeTarget {
            kind: AnalyzeKind::Dir,
            scope: Some(scope.clone()),
            symbol_name: None,
        });
    }

    let files = resolve_file(conn, stripped, path_scope).unwrap_or_default();
    if files.len() > 1 {
        let lines = files
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  ");
        let extra = if files.len() > 10 {
            format!("\n  ... and {} more", files.len() - 10)
        } else {
            String::new()
        };
        anyhow::bail!("ambiguous file {:?}:\n  {}{}", target, lines, extra);
    }
    if files.len() == 1 {
        return Ok(AnalyzeTarget {
            kind: AnalyzeKind::File,
            scope: Some(files[0].clone()),
            symbol_name: None,
        });
    }

    Ok(AnalyzeTarget {
        kind: AnalyzeKind::Symbol,
        scope: None,
        symbol_name: Some(stripped.to_string()),
    })
}

pub fn list_dir_files(
    conn: &rusqlite::Connection,
    scope: &str,
    include_tests: bool,
) -> Vec<String> {
    let paths = list_indexed_paths_in_scope(conn, scope).unwrap_or_default();
    let filtered: Vec<String> = if !include_tests {
        paths
            .into_iter()
            .filter(|p| !crate::analyze::common::is_test_path(p))
            .collect()
    } else {
        paths
    };
    let scope_trimmed = scope.trim_end_matches('/');
    filtered
        .into_iter()
        .filter(|p| p != scope_trimmed)
        .collect()
}
