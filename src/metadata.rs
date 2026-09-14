//! Unified reindex metadata persisted next to index.db.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cache;
use crate::paths::normalize_path_scope;
use crate::project::Language;

pub const METADATA_FILENAME: &str = "metadata.json";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexMetadata {
    pub scope_paths: Option<Vec<String>>,
    pub exclude_globs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MetadataUpdate<T> {
    #[default]
    Unset,
    Set(T),
}

pub fn metadata_path(project_root: &Path) -> PathBuf {
    cache::get_cache_dir(project_root).join(METADATA_FILENAME)
}

pub fn load_metadata(project_root: &Path) -> IndexMetadata {
    let path = metadata_path(project_root);
    if !path.is_file() {
        return IndexMetadata::default();
    }
    let content = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return IndexMetadata::default(),
    };
    let data: serde_json::Value = match serde_json::from_str(&content) {
        Ok(value) => value,
        Err(_) => return IndexMetadata::default(),
    };
    let obj = match data.as_object() {
        Some(object) => object,
        None => return IndexMetadata::default(),
    };
    IndexMetadata {
        scope_paths: read_string_list(obj.get("scope"), "paths"),
        exclude_globs: read_string_list(obj.get("exclude"), "globs"),
    }
}

pub fn save_metadata(project_root: &Path, metadata: &IndexMetadata) -> anyhow::Result<()> {
    let path = metadata_path(project_root);
    if metadata.scope_paths.is_none() && metadata.exclude_globs.is_none() {
        if path.is_file() {
            fs::remove_file(&path)?;
        }
        return Ok(());
    }

    let mut payload = serde_json::Map::new();
    if let Some(ref paths) = metadata.scope_paths {
        payload.insert("scope".to_string(), serde_json::json!({ "paths": paths }));
    }
    if let Some(ref globs) = metadata.exclude_globs {
        payload.insert("exclude".to_string(), serde_json::json!({ "globs": globs }));
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        &path,
        format!("{}\n", serde_json::to_string_pretty(&payload)?),
    )?;
    Ok(())
}

fn read_string_list(section: Option<&serde_json::Value>, key: &str) -> Option<Vec<String>> {
    let section = section?.as_object()?;
    let raw = section.get(key)?.as_array()?;
    if raw.is_empty() {
        return None;
    }
    let items: Option<Vec<String>> = raw
        .iter()
        .map(|value| value.as_str().map(|s| s.to_string()))
        .collect();
    items
}

pub fn apply_metadata_updates(
    project_root: &Path,
    fresh: bool,
    scope_paths: MetadataUpdate<Vec<String>>,
    exclude_globs: MetadataUpdate<Vec<String>>,
) -> anyhow::Result<IndexMetadata> {
    let (mut scope, mut exclude) = if fresh {
        (None, None)
    } else {
        let current = load_metadata(project_root);
        (current.scope_paths.clone(), current.exclude_globs.clone())
    };

    let mut changed = fresh;
    if let MetadataUpdate::Set(paths) = scope_paths {
        changed = true;
        scope = if paths.is_empty() { None } else { Some(paths) };
    }
    if let MetadataUpdate::Set(globs) = exclude_globs {
        changed = true;
        exclude = if globs.is_empty() { None } else { Some(globs) };
    }

    let result = IndexMetadata {
        scope_paths: scope,
        exclude_globs: exclude,
    };
    if changed {
        save_metadata(project_root, &result)?;
    }
    Ok(result)
}

#[derive(Debug, Clone, Default)]
pub struct ReindexOptions {
    pub path: Vec<String>,
    pub exclude_groups: Vec<Vec<String>>,
    pub fresh: bool,
}

pub fn apply_reindex_metadata(
    project_root: &Path,
    language: Language,
    options: &ReindexOptions,
) -> anyhow::Result<()> {
    if !options.path.is_empty() && language != Language::TypeScript {
        anyhow::bail!("reindex --path is only supported for TypeScript projects");
    }

    let scope_update = if options.path.is_empty() {
        MetadataUpdate::Unset
    } else {
        let mut scope_paths = Vec::new();
        for path in &options.path {
            let normalized = normalize_path_scope(path, project_root)?;
            scope_paths.push(normalized);
        }
        eprintln!("Index scope: {}", scope_paths.join(", "));
        eprintln!(
            "Warning: scoped reindex replaces the cache with only these projects; run reindex --fresh to restore the full index"
        );
        MetadataUpdate::Set(scope_paths)
    };

    let exclude_update = if options.exclude_groups.is_empty() {
        MetadataUpdate::Unset
    } else {
        let exclude_globs: Vec<String> = options
            .exclude_groups
            .iter()
            .flat_map(|group| group.iter().cloned())
            .collect();
        if !exclude_globs.is_empty() {
            eprintln!("Index exclude: {}", exclude_globs.join(", "));
        }
        MetadataUpdate::Set(exclude_globs)
    };

    apply_metadata_updates(project_root, options.fresh, scope_update, exclude_update)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_save_and_load_round_trip() {
        let tmp = TempDir::new().unwrap();
        let metadata = IndexMetadata {
            scope_paths: Some(vec!["packages/api".to_string()]),
            exclude_globs: Some(vec!["**/*.test.ts".to_string()]),
        };
        save_metadata(tmp.path(), &metadata).unwrap();
        assert_eq!(load_metadata(tmp.path()), metadata);
        let data: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(metadata_path(tmp.path())).unwrap()).unwrap();
        assert_eq!(
            data,
            serde_json::json!({
                "scope": { "paths": ["packages/api"] },
                "exclude": { "globs": ["**/*.test.ts"] }
            })
        );
    }

    #[test]
    fn test_empty_metadata_deletes_file() {
        let tmp = TempDir::new().unwrap();
        save_metadata(
            tmp.path(),
            &IndexMetadata {
                scope_paths: Some(vec!["packages/api".to_string()]),
                exclude_globs: None,
            },
        )
        .unwrap();
        save_metadata(tmp.path(), &IndexMetadata::default()).unwrap();
        assert!(!metadata_path(tmp.path()).is_file());
    }
}
