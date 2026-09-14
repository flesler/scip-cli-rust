//! Persisted index exclude globs and path matching.

use std::collections::HashSet;
use std::path::Path;

use regex::Regex;
use serde::Deserialize;

use crate::cache;
use crate::config;

pub const EXCLUDE_FILENAME: &str = "index-exclude.json";

#[derive(Deserialize)]
struct PersistedExclude {
    globs: Option<Vec<String>>,
}

fn exclude_path(project_root: &Path) -> std::path::PathBuf {
    cache::get_cache_dir(project_root).join(EXCLUDE_FILENAME)
}

pub fn load_persisted_exclude_globs(project_root: &Path) -> Vec<String> {
    let path = exclude_path(project_root);
    if !path.is_file() {
        return Vec::new();
    }
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let data: PersistedExclude = match serde_json::from_str(&text) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    data.globs.unwrap_or_default()
}

pub fn save_persisted_exclude_globs(
    project_root: &Path,
    globs: Option<&[String]>,
) -> anyhow::Result<()> {
    let path = exclude_path(project_root);
    if globs.is_none() || globs.is_some_and(|g| g.is_empty()) {
        if path.is_file() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    let globs = globs.unwrap();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let payload = serde_json::json!({ "globs": globs });
    std::fs::write(
        &path,
        format!("{}\n", serde_json::to_string_pretty(&payload)?),
    )?;
    Ok(())
}

pub fn resolve_exclude_globs(project_root: &Path) -> anyhow::Result<Vec<String>> {
    let settings = config::load_project_config(project_root)?;
    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    for glob in settings
        .exclude_globs
        .iter()
        .chain(load_persisted_exclude_globs(project_root).iter())
    {
        if !glob.is_empty() && seen.insert(glob.clone()) {
            merged.push(glob.clone());
        }
    }
    Ok(merged)
}

fn glob_to_regex(pattern: &str) -> Regex {
    let binding = pattern.replace('\\', "/");
    let normalized = binding.trim_start_matches('/');
    let mut parts = String::new();
    let chars: Vec<char> = normalized.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '*' {
            if index + 1 < chars.len() && chars[index + 1] == '*' {
                if index + 2 < chars.len() && chars[index + 2] == '/' {
                    parts.push_str("(?:.+/)?");
                    index += 3;
                    continue;
                }
                parts.push_str(".*");
                index += 2;
                continue;
            }
            parts.push_str("[^/]*");
            index += 1;
            continue;
        }
        if ch == '?' {
            parts.push_str("[^/]");
            index += 1;
            continue;
        }
        if ".^$+{}|()[]".contains(ch) {
            parts.push('\\');
        }
        parts.push(ch);
        index += 1;
    }
    Regex::new(&format!("^{}$", parts)).unwrap_or_else(|_| Regex::new("^$").unwrap())
}

pub fn path_matches_glob(relative_path: &str, pattern: &str) -> bool {
    let path_binding = relative_path.replace('\\', "/");
    let path = path_binding.trim_start_matches('/');
    let glob_binding = pattern.replace('\\', "/");
    let glob = glob_binding.trim_start_matches('/');
    if glob.is_empty() {
        return false;
    }
    let target = if glob.contains('/') {
        path.to_string()
    } else {
        path.rsplit('/').next().unwrap_or(path).to_string()
    };
    glob_to_regex(glob).is_match(&target)
}

pub fn path_matches_any_glob(relative_path: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    patterns
        .iter()
        .any(|pattern| path_matches_glob(relative_path, pattern))
}
