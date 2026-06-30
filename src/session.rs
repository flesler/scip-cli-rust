// Command session setup and single-match resolution helpers

use anyhow::{Context, Result};
use rusqlite::Connection;
use std::path::PathBuf;

use crate::config;
use crate::indexing;
use crate::project;

pub fn setup() -> Result<(Connection, PathBuf)> {
    let project_root = project::find_project_root(None).context("Could not find project root")?;

    config::load_project_config(&project_root)?;
    let db = indexing::get_db(Some(&project_root))?;

    Ok((db, project_root))
}
