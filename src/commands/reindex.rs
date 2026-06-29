use crate::indexing;
use crate::project;
use anyhow::Result;

pub fn main(path: Vec<String>) -> Result<()> {
    let (project_root, language) = project::find_project_root_and_language(None)
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    eprintln!(
        "Reindexing project at {} ({})",
        project_root.display(),
        language.as_str()
    );

    indexing::reindex(&project_root, &path)?;

    eprintln!("Reindex complete");

    Ok(())
}
