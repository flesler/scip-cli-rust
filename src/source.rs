use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::Mutex;

use crate::queries;
use crate::symbols;

type ResolvedPathCache = HashMap<(String, String), Option<PathBuf>>;

static RESOLVED_PATHS: LazyLock<Mutex<ResolvedPathCache>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn resolve_source_path(project_root: &Path, relative_path: &str) -> Option<std::path::PathBuf> {
    let cache_key = (
        project_root.to_string_lossy().to_string(),
        relative_path.to_string(),
    );
    {
        let cache = RESOLVED_PATHS.lock().unwrap();
        if let Some(cached) = cache.get(&cache_key) {
            return cached.clone();
        }
    }
    let root = project_root.canonicalize().ok()?;
    let full_path = root.join(relative_path);
    let full_path = full_path.canonicalize().ok()?;
    if full_path.strip_prefix(&root).is_err() {
        let mut cache = RESOLVED_PATHS.lock().unwrap();
        cache.insert(cache_key, None);
        return None;
    }
    let result = Some(full_path);
    let mut cache = RESOLVED_PATHS.lock().unwrap();
    cache.insert(cache_key, result.clone());
    result
}

pub fn read_source_lines(
    project_root: &Path,
    relative_path: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Option<Vec<String>> {
    let full_path = resolve_source_path(project_root, relative_path)?;
    let content = fs::read_to_string(&full_path).ok()?;
    let lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
    match (start_line, end_line) {
        (Some(s), Some(e)) => {
            if s >= lines.len() {
                return Some(vec![]);
            }
            let end = e.min(lines.len().saturating_sub(1));
            if s > end {
                return Some(vec![]);
            }
            Some(lines[s..=end].to_vec())
        }
        _ => Some(lines),
    }
}

static FALLBACK_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    vec![
        Regex::new(r"^\s*(?:async\s+)?(\w+)\s*[\(<]").unwrap(),
        Regex::new(
            r"^\s*(?:public\s+|private\s+|protected\s+|static\s+|readonly\s+)*(\w+)\s*\??\s*[:=(]",
        )
        .unwrap(),
        Regex::new(r"^\s*(?:public\s+|private\s+|protected\s+|static\s+|readonly\s+)*(\w+)\s*\(")
            .unwrap(),
        Regex::new(r"^\s*(\w+)\s*\([^)]*\)\s*:\s*").unwrap(),
    ]
});

fn fallback_def_location(
    conn: &rusqlite::Connection,
    project_root: &Path,
    symbol_str: &str,
) -> Option<(String, usize, usize)> {
    let rel_path = queries::resolve_document_path(conn, symbol_str)?;
    let leaf = symbols::extract_leaf_name(symbol_str);
    let lines = read_source_lines(project_root, &rel_path, None, None)?;
    for (i, line) in lines.iter().enumerate() {
        for pattern in FALLBACK_PATTERNS.iter() {
            if let Some(caps) = pattern.captures(line) {
                if let Some(m) = caps.get(1) {
                    if m.as_str() == leaf {
                        return Some((rel_path, i, i));
                    }
                }
            }
        }
    }
    None
}

pub fn resolve_def_location(
    conn: &rusqlite::Connection,
    project_root: &Path,
    symbol_id: i64,
    symbol_str: &str,
) -> Option<(String, i64, i64)> {
    if let Some(row) = queries::get_def_location(conn, symbol_id) {
        return Some(row);
    }
    fallback_def_location(conn, project_root, symbol_str).map(|(p, s, e)| (p, s as i64, e as i64))
}
