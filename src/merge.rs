use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::symbols;

pub fn merge_sqlite_indexes(part_paths: &[PathBuf], output_path: &Path) -> anyhow::Result<()> {
    if part_paths.is_empty() {
        anyhow::bail!("at least one input is required");
    }

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if output_path.exists() {
        fs::remove_file(output_path)?;
    }

    fs::copy(&part_paths[0], output_path)?;
    let dest = Connection::open(output_path)?;

    for part_path in &part_paths[1..] {
        merge_one_database(&dest, part_path)?;
    }

    dest.execute_batch("COMMIT")?;
    Ok(())
}

fn merge_one_database(dest: &Connection, part_path: &Path) -> anyhow::Result<()> {
    dest.execute_batch(&format!("ATTACH DATABASE '{}' AS src", part_path.display()))?;

    dest.execute_batch(
        "
        CREATE TEMPORARY TABLE doc_map (old_id INTEGER, new_id INTEGER);
        CREATE TEMPORARY TABLE symbol_map (old_id INTEGER, new_id INTEGER);
        CREATE TEMPORARY TABLE chunk_map (old_id INTEGER, new_id INTEGER);
        BEGIN;
    ",
    )?;

    dest.execute_batch(
        "
        INSERT OR IGNORE INTO documents (relative_path)
        SELECT relative_path FROM src.documents;
        
        INSERT INTO doc_map (old_id, new_id)
        SELECT src.id, dest.id
        FROM src.documents src
        JOIN documents dest ON dest.relative_path = src.relative_path;
    ",
    )?;

    let exclude = symbols::sql_exclude_variable_symbols("symbol");
    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO global_symbols (symbol, display_name, kind)
         SELECT symbol, display_name, kind
         FROM src.global_symbols
         WHERE {};",
        exclude
    ))?;

    dest.execute_batch(
        "
        INSERT INTO symbol_map (old_id, new_id)
        SELECT src.id, dest.id
        FROM src.global_symbols src
        JOIN global_symbols dest ON dest.symbol = src.symbol;
    ",
    )?;

    dest.execute_batch(
        "
        INSERT OR IGNORE INTO chunks (document_id, chunk_index, start_line, end_line, occurrences)
        SELECT dm.new_id, src.chunk_index, src.start_line, src.end_line, src.occurrences
        FROM src.chunks src
        JOIN doc_map dm ON dm.old_id = src.document_id
        WHERE NOT EXISTS (
            SELECT 1 FROM chunks
            WHERE document_id = dm.new_id
            AND chunk_index = src.chunk_index
        );
        
        INSERT INTO chunk_map (old_id, new_id)
        SELECT src.id, dest.id
        FROM src.chunks src
        JOIN doc_map dm ON dm.old_id = src.document_id
        JOIN chunks dest ON dest.document_id = dm.new_id AND dest.chunk_index = src.chunk_index;
    ",
    )?;

    dest.execute_batch(
        "
        INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role)
        SELECT cm.new_id, sm.new_id, src.role
        FROM src.mentions src
        JOIN chunk_map cm ON cm.old_id = src.chunk_id
        JOIN symbol_map sm ON sm.old_id = src.symbol_id;
    ",
    )?;

    dest.execute_batch(
        "
        INSERT OR IGNORE INTO defn_enclosing_ranges (
            document_id, symbol_id, start_line, start_char, end_line, end_char
        )
        SELECT dm.new_id, sm.new_id, src.start_line, src.start_char, src.end_line, src.end_char
        FROM src.defn_enclosing_ranges src
        JOIN doc_map dm ON dm.old_id = src.document_id
        JOIN symbol_map sm ON sm.old_id = src.symbol_id;
    ",
    )?;

    dest.execute_batch(
        "
        COMMIT;
        DROP TABLE doc_map;
        DROP TABLE symbol_map;
        DROP TABLE chunk_map;
    ",
    )?;

    dest.execute_batch("DETACH DATABASE src")?;

    Ok(())
}
