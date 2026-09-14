use crate::exclude;
use crate::indexing;
use crate::project;
use anyhow::Result;

pub fn main(path: Vec<String>, with_external: bool, exclude_args: Vec<String>) -> Result<()> {
    let (project_root, language) = project::find_project_root_and_language(None)
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    eprintln!(
        "Reindexing project at {} ({})",
        project_root.display(),
        language.as_str()
    );

    if with_external {
        std::env::set_var("SCIP_CLI_KEEP_EXTERNAL", "1");
    }

    if !exclude_args.is_empty() {
        exclude::save_persisted_exclude_globs(&project_root, Some(&exclude_args))?;
        eprintln!("Index exclude: {}", exclude_args.join(", "));
    } else {
        exclude::save_persisted_exclude_globs(&project_root, None)?;
    }

    indexing::reindex(&project_root, &path)?;

    eprintln!("Reindex complete");

    Ok(())
}
