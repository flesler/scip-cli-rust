use anyhow::Result;
use crate::session;
use crate::queries;
use crate::output;

pub fn main(file: String, limit: usize, path: Option<String>) -> Result<()> {
    let (db, _project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let file_path = queries::resolve_file(&db, &file, path_scope)?;
    if file_path.is_empty() {
        eprintln!("File '{}' not found", file);
        return Ok(());
    }

    let symbols = queries::get_file_symbols(&db, &file_path[0], None)?;
    if symbols.is_empty() {
        eprintln!("No symbols found in '{}'", file_path[0]);
        return Ok(());
    }

    let symbol_ids: Vec<i64> = symbols.iter().map(|(id, _, _, _, _)| *id).collect();
    let importers = queries::get_importer_paths(&db, &symbol_ids, &file_path[0], Some(limit + 1))?;
    
    if importers.is_empty() {
        eprintln!("No reverse dependencies found for '{}'", file_path[0]);
        return Ok(());
    }

    let importers = output::limit_and_warn(importers, limit, "reverse dependencies");

    for path in importers {
        println!("{}", path);
    }

    Ok(())
}
