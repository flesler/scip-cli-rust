use crate::output;
use crate::queries;
use crate::session;
use anyhow::Result;
use std::collections::HashMap;

type FileSymbolRow = (i64, String, Option<String>, Option<i64>, Option<i64>);

pub fn main(file: String, limit: usize, path: Option<String>, freq: bool) -> Result<()> {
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

    let symbols = if freq {
        sort_by_frequency(symbols)
    } else {
        symbols
    };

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

fn sort_by_frequency(symbols: Vec<FileSymbolRow>) -> Vec<FileSymbolRow> {
    // Count occurrences of each symbol name
    let mut freq_map: HashMap<String, usize> = HashMap::new();
    for (_, symbol, _, _, _) in &symbols {
        let name = crate::symbols::extract_leaf_name(symbol);
        *freq_map.entry(name).or_insert(0) += 1;
    }

    // Collect into a vec and sort by frequency (descending), then by name for ties
    let mut sorted = symbols;
    sorted.sort_by(|a, b| {
        let name_a = crate::symbols::extract_leaf_name(&a.1);
        let name_b = crate::symbols::extract_leaf_name(&b.1);
        let freq_a = freq_map.get(&name_a).unwrap_or(&0);
        let freq_b = freq_map.get(&name_b).unwrap_or(&0);

        // Sort by frequency descending first
        freq_b
            .cmp(freq_a)
            // Then by name ascending for ties
            .then_with(|| name_a.cmp(&name_b))
    });

    sorted
}
