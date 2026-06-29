use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

pub fn main(path: Option<String>) -> Result<()> {
    let skill_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("commands")
        .join("SKILL.md");

    let content = fs::read_to_string(&skill_path)
        .with_context(|| format!("Failed to read SKILL.md from {:?}", skill_path))?;

    if let Some(target_path) = path {
        let target = PathBuf::from(shellexpand::tilde(&target_path).as_ref());
        let target = if target.extension().is_none() {
            target.join("SKILL.md")
        } else {
            target
        };

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create directory {:?}", parent))?;
        }

        fs::write(&target, &content)
            .with_context(|| format!("Failed to write SKILL.md to {:?}", target))?;

        eprintln!("Installed skill to {}", target.display());
    } else {
        print!("{}", content);
    }

    Ok(())
}
