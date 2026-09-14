use std::path::Path;

use crate::metadata::{load_metadata, save_metadata, IndexMetadata};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexScope {
    pub paths: Vec<String>,
}

pub fn load_index_scope(project_root: &Path) -> Option<IndexScope> {
    let metadata = load_metadata(project_root);
    metadata
        .scope_paths
        .filter(|paths| !paths.is_empty())
        .map(|paths| IndexScope { paths })
}

#[allow(dead_code)]
pub fn save_index_scope(project_root: &Path, paths: Option<&[String]>) -> anyhow::Result<()> {
    let current = load_metadata(project_root);
    save_metadata(
        project_root,
        &IndexMetadata {
            scope_paths: paths.map(|items| items.to_vec()),
            exclude_globs: current.exclude_globs,
        },
    )?;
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
