use std::path::Path;

use crate::indexing;
use crate::metadata::{apply_metadata_updates, MetadataUpdate};
use crate::paths::normalize_path_scope;
use crate::project::{find_project_root_and_language, Language};
use anyhow::Result;

pub struct ReindexOptions {
    pub path: Vec<String>,
    pub exclude_groups: Vec<Vec<String>>,
    pub fresh: bool,
}

pub fn apply_reindex_metadata(
    project_root: &Path,
    language: Language,
    options: &ReindexOptions,
) -> Result<()> {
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

pub fn main(
    path: Vec<String>,
    with_external: bool,
    exclude_groups: Vec<Vec<String>>,
    fresh: bool,
) -> Result<()> {
    let (project_root, language) = find_project_root_and_language(None)
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    eprintln!(
        "Reindexing project at {} ({})",
        project_root.display(),
        language.as_str()
    );

    if with_external {
        std::env::set_var("SCIP_CLI_KEEP_EXTERNAL", "1");
    }

    let options = ReindexOptions {
        path,
        exclude_groups,
        fresh,
    };
    apply_reindex_metadata(&project_root, language, &options)?;

    indexing::reindex(&project_root, &options.path)?;

    eprintln!("Reindex complete");

    Ok(())
}
