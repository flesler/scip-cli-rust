use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::sql;
use crate::symbols;

const MAX_MERGE_BATCH_SIZE: usize = 9;

fn merge_batch_size() -> usize {
    if let Ok(val) = std::env::var("SCIP_CLI_MERGE_BATCH_SIZE") {
        if let Ok(parsed) = val.parse::<usize>() {
            if (1..=MAX_MERGE_BATCH_SIZE).contains(&parsed) {
                return parsed;
            }
            if parsed > MAX_MERGE_BATCH_SIZE {
                eprintln!(
                    "Warning: SCIP_CLI_MERGE_BATCH_SIZE={} exceeds SQLite limit ({}), using {}",
                    parsed, MAX_MERGE_BATCH_SIZE, MAX_MERGE_BATCH_SIZE
                );
                return MAX_MERGE_BATCH_SIZE;
            }
        }
    }
    MAX_MERGE_BATCH_SIZE
}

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
    sql::configure_bulk_write_connection(&dest);

    let batch_size = merge_batch_size();
    let mut remaining = &part_paths[1..];
    while !remaining.is_empty() {
        let batch_end = remaining.len().min(batch_size);
        let batch = &remaining[..batch_end];
        merge_attached_sources(&dest, batch)?;
        remaining = &remaining[batch_end..];
    }

    dest.execute_batch("COMMIT")?;
    Ok(())
}

fn merge_attached_sources(dest: &Connection, part_paths: &[PathBuf]) -> anyhow::Result<()> {
    let mut aliases: Vec<String> = Vec::new();
    for (index, part_path) in part_paths.iter().enumerate() {
        let alias = format!("src{}", index);
        dest.execute_batch(&format!(
            "ATTACH DATABASE '{}' AS {}",
            part_path.display(),
            alias
        ))?;
        aliases.push(alias);
    }

    for alias in &aliases {
        merge_one_attached(dest, alias)?;
    }

    for alias in &aliases {
        dest.execute_batch(&format!("DETACH DATABASE {}", alias))?;
    }

    Ok(())
}

fn create_merge_maps(dest: &Connection) -> anyhow::Result<()> {
    dest.execute_batch(
        "CREATE TEMPORARY TABLE doc_map (old_id INTEGER NOT NULL, new_id INTEGER NOT NULL);
         CREATE TEMPORARY TABLE symbol_map (old_id INTEGER NOT NULL, new_id INTEGER NOT NULL);
         CREATE TEMPORARY TABLE chunk_map (old_id INTEGER NOT NULL, new_id INTEGER NOT NULL);
         CREATE INDEX doc_map_old_id ON doc_map(old_id);
         CREATE INDEX symbol_map_old_id ON symbol_map(old_id);
         CREATE INDEX chunk_map_old_id ON chunk_map(old_id);",
    )?;
    Ok(())
}

fn drop_merge_maps(dest: &Connection) -> anyhow::Result<()> {
    dest.execute_batch(
        "DROP TABLE IF EXISTS doc_map;
         DROP TABLE IF EXISTS symbol_map;
         DROP TABLE IF EXISTS chunk_map;",
    )?;
    Ok(())
}

fn merge_one_attached(dest: &Connection, alias: &str) -> anyhow::Result<()> {
    create_merge_maps(dest)?;

    dest.execute_batch("BEGIN")?;

    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO documents (relative_path)
         SELECT relative_path FROM {}.documents;",
        alias
    ))?;

    dest.execute_batch(&format!(
        "INSERT INTO doc_map (old_id, new_id)
         SELECT {}.id, main_doc.id
         FROM {}.documents src
         JOIN documents main_doc ON main_doc.relative_path = {}.relative_path;",
        alias, alias, alias
    ))?;

    let exclude = symbols::sql_exclude_variable_symbols("symbol");
    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO global_symbols (symbol, display_name, kind)
         SELECT symbol, display_name, kind
         FROM {}.global_symbols
         WHERE {};",
        alias, exclude
    ))?;

    dest.execute_batch(&format!(
        "INSERT INTO symbol_map (old_id, new_id)
         SELECT {}.id, main_sym.id
         FROM {}.global_symbols src
         JOIN global_symbols main_sym ON main_sym.symbol = {}.symbol;",
        alias, alias, alias
    ))?;

    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO chunks (document_id, chunk_index, start_line, end_line, occurrences)
         SELECT dm.new_id, src.chunk_index, src.start_line, src.end_line, src.occurrences
         FROM {}.chunks src
         JOIN doc_map dm ON dm.old_id = src.document_id
         LEFT JOIN chunks existing
             ON existing.document_id = dm.new_id AND existing.chunk_index = src.chunk_index
         WHERE existing.id IS NULL;",
        alias
    ))?;

    dest.execute_batch(&format!(
        "INSERT INTO chunk_map (old_id, new_id)
         SELECT {}.id, main_chunk.id
         FROM {}.chunks src
         JOIN doc_map dm ON dm.old_id = src.document_id
         JOIN chunks main_chunk
             ON main_chunk.document_id = dm.new_id AND main_chunk.chunk_index = src.chunk_index;",
        alias, alias
    ))?;

    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role)
         SELECT cm.new_id, sm.new_id, src.role
         FROM {}.mentions src
         JOIN chunk_map cm ON cm.old_id = src.chunk_id
         JOIN symbol_map sm ON sm.old_id = src.symbol_id;",
        alias
    ))?;

    dest.execute_batch(&format!(
        "INSERT OR IGNORE INTO defn_enclosing_ranges (
            document_id, symbol_id, start_line, start_char, end_line, end_char
        )
        SELECT dm.new_id, sm.new_id, src.start_line, src.start_char, src.end_line, src.end_char
        FROM {}.defn_enclosing_ranges src
        JOIN doc_map dm ON dm.old_id = src.document_id
        JOIN symbol_map sm ON sm.old_id = src.symbol_id;",
        alias
    ))?;

    dest.execute_batch("COMMIT")?;
    drop_merge_maps(dest)?;

    Ok(())
}
