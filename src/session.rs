// Command session setup and single-match resolution helpers

use anyhow::{Context, Result};
use rusqlite::Connection;
use std::path::PathBuf;

use crate::config;
use crate::indexing;
use crate::output;
use crate::project;
use crate::queries;

pub fn setup() -> Result<(Connection, PathBuf)> {
    let project_root = project::find_project_root(None).context("Could not find project root")?;

    config::load_project_config(&project_root)?;
    let db = indexing::get_db(Some(&project_root))?;

    Ok((db, project_root))
}

#[allow(dead_code)]
pub fn resolve_one_symbol(
    db: &Connection,
    name: &str,
    kind_filter: Option<&str>,
    path_scope: Option<&str>,
) -> Result<(i64, String, Option<String>)> {
    let symbols = queries::resolve_symbol(db, name, kind_filter, Some(2), path_scope)?;

    if symbols.is_empty() {
        anyhow::bail!("Symbol '{}' not found", name);
    }

    output::warn_ambiguous(name, &symbols, "symbol");
    Ok(symbols[0].clone())
}

#[allow(dead_code)]
pub fn resolve_one_file(
    db: &Connection,
    pattern: &str,
    path_scope: Option<&str>,
) -> Result<String> {
    let files = queries::resolve_file(db, pattern, path_scope)?;

    if files.is_empty() {
        anyhow::bail!("File '{}' not found", pattern);
    }

    if files.len() > 1 {
        eprintln!(
            "Ambiguous file '{}' ({} matches). Using first match: {}",
            pattern,
            files.len(),
            files[0]
        );
    }
    Ok(files[0].clone())
}
