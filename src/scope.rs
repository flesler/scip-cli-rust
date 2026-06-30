use std::fs;
use std::path::Path;

use crate::cache;

pub const SCOPE_FILENAME: &str = "index-scope.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexScope {
    pub paths: Vec<String>,
}

fn scope_path(project_root: &Path) -> std::path::PathBuf {
    cache::get_cache_dir(project_root).join(SCOPE_FILENAME)
}

pub fn load_index_scope(project_root: &Path) -> Option<IndexScope> {
    let path = scope_path(project_root);
    if !path.is_file() {
        return None;
    }
    let content = fs::read_to_string(&path).ok()?;
    let data: serde_json::Value = serde_json::from_str(&content).ok()?;
    let obj = data.as_object()?;
    let raw_paths = obj.get("paths")?.as_array()?;
    if raw_paths.is_empty() {
        return None;
    }
    let paths: Vec<String> = raw_paths
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    if paths.len() != raw_paths.len() {
        return None;
    }
    Some(IndexScope { paths })
}

#[allow(dead_code)]
pub fn save_index_scope(project_root: &Path, paths: Option<&[String]>) -> anyhow::Result<()> {
    let path = scope_path(project_root);
    match paths {
        None | Some(&[]) => {
            if path.is_file() {
                fs::remove_file(&path)?;
            }
        }
        Some(paths) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let data = serde_json::json!({ "paths": paths });
            fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&data)?))?;
        }
    }
    Ok(())
}

pub fn project_in_scope(project: &Path, scope_paths: &[String]) -> bool {
    let proj = project.to_string_lossy().replace('\\', "/");
    for prefix in scope_paths {
        let p = prefix.trim_end_matches('/');
        if proj == p || proj.starts_with(&format!("{}/", p)) {
            return true;
        }
    }
    false
}

pub fn projects_matching_scope(
    projects: &[std::path::PathBuf],
    scope_paths: &[String],
) -> Vec<std::path::PathBuf> {
    projects
        .iter()
        .filter(|p| project_in_scope(p, scope_paths))
        .cloned()
        .collect()
}
