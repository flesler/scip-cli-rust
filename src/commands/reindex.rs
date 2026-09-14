use crate::indexing;
use crate::project::find_project_root_and_language;
use anyhow::Result;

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

    let options = crate::metadata::ReindexOptions {
        path,
        exclude_groups,
        fresh,
    };

    indexing::reindex(&project_root, language, &options)?;

    eprintln!("Reindex complete");

    Ok(())
}
