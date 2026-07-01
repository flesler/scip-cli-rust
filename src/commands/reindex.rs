use crate::indexing;
use crate::project;
use anyhow::Result;

pub fn main(path: Vec<String>, with_external: bool) -> Result<()> {
    let (project_root, language) = project::find_project_root_and_language(None)
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    eprintln!(
        "Reindexing project at {} ({})",
        project_root.display(),
        language.as_str()
    );

    // Pass --with-external flag to indexer via environment
    if with_external {
        std::env::set_var("SCIP_CLI_KEEP_EXTERNAL", "1");
    }

    indexing::reindex(&project_root, &path)?;

    eprintln!("Reindex complete");

    Ok(())
}
