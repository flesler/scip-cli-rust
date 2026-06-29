use crate::output;
use crate::queries;
use crate::session;
use anyhow::Result;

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

    let symbols = output::limit_and_warn(symbols, limit, "symbols");

    for (_id, symbol, display, start_line, end_line) in symbols {
        if symbol.ends_with('/') {
            continue;
        }
        let name = display.unwrap_or_else(|| crate::symbols::extract_leaf_name(&symbol));
        let kind = crate::symbols::infer_kind(&symbol);

        if let (Some(start), Some(end)) = (start_line, end_line) {
            println!("{}-{} {} {}", start + 1, end + 1, kind, name);
        } else {
            println!("{} {} {}", start_line.unwrap_or(0) + 1, kind, name);
        }
    }

    Ok(())
}
