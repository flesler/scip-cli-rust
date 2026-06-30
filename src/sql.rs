use crate::debug;
use rusqlite::{params_from_iter, Connection};

/// Execute a query and return all rows as vectors of rusqlite::Value.
pub fn query_all(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::types::ToSql],
) -> rusqlite::Result<Vec<Vec<rusqlite::types::Value>>> {
    if debug::is_debug() {
        let truncated = if sql.len() > 200 { &sql[..200] } else { sql };
        eprintln!("SQL: {} | params: {:?}", truncated.trim(), params.len());
    }
    let mut stmt = conn.prepare(sql)?;
    let col_count = stmt.column_count();
    let rows = stmt.query_map(params_from_iter(params), |row| {
        let mut values = Vec::with_capacity(col_count);
        for i in 0..col_count {
            values.push(
                row.get::<_, rusqlite::types::Value>(i)
                    .unwrap_or(rusqlite::types::Value::Null),
            );
        }
        Ok(values)
    })?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

/// Execute a query and return the first row, or None.
pub fn query_one(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::types::ToSql],
) -> rusqlite::Result<Option<Vec<rusqlite::types::Value>>> {
    if debug::is_debug() {
        let truncated = if sql.len() > 200 { &sql[..200] } else { sql };
        eprintln!("SQL: {} | params: {:?}", truncated.trim(), params.len());
    }
    let mut stmt = conn.prepare(sql)?;
    let col_count = stmt.column_count();
    let mut rows = stmt.query_map(params_from_iter(params), |row| {
        let mut values = Vec::with_capacity(col_count);
        for i in 0..col_count {
            values.push(
                row.get::<_, rusqlite::types::Value>(i)
                    .unwrap_or(rusqlite::types::Value::Null),
            );
        }
        Ok(values)
    })?;
    match rows.next() {
        Some(Ok(row)) => Ok(Some(row)),
        Some(Err(e)) => Err(e),
        None => Ok(None),
    }
}

/// Execute a statement (INSERT, UPDATE, DELETE, etc).
#[allow(dead_code)]
pub fn execute(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::types::ToSql],
) -> rusqlite::Result<usize> {
    if debug::is_debug() {
        let truncated = if sql.len() > 200 { &sql[..200] } else { sql };
        eprintln!("SQL: {} | params: {:?}", truncated.trim(), params.len());
    }
    conn.execute(sql, params_from_iter(params))
}

pub fn escape_like(s: &str) -> String {
    s.replace('%', "\\%").replace('_', "\\_")
}

/// Create the standard SCIP-like schema for testing.
#[allow(dead_code)]
pub fn initialize_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS documents (
            id INTEGER PRIMARY KEY,
            relative_path TEXT NOT NULL UNIQUE
        );
        CREATE TABLE IF NOT EXISTS chunks (
            id INTEGER PRIMARY KEY,
            document_id INTEGER NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS global_symbols (
            id INTEGER PRIMARY KEY,
            symbol TEXT NOT NULL UNIQUE,
            display_name TEXT,
            kind INTEGER
        );
        CREATE TABLE IF NOT EXISTS mentions (
            chunk_id INTEGER NOT NULL,
            symbol_id INTEGER NOT NULL,
            role INTEGER NOT NULL,
            PRIMARY KEY (chunk_id, symbol_id, role)
        );
        CREATE TABLE IF NOT EXISTS defn_enclosing_ranges (
            id INTEGER PRIMARY KEY,
            document_id INTEGER NOT NULL,
            symbol_id INTEGER NOT NULL,
            start_line INTEGER NOT NULL,
            start_char INTEGER NOT NULL DEFAULT 0,
            end_line INTEGER NOT NULL,
            end_char INTEGER NOT NULL DEFAULT 0
        );",
    )
}

pub fn configure_read_connection(conn: &Connection) {
    conn.execute_batch(
        "PRAGMA query_only = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -64000;
         PRAGMA mmap_size = 268435456;",
    )
    .ok();
}

pub fn configure_bulk_write_connection(conn: &Connection) {
    conn.execute_batch(
        "PRAGMA journal_mode = OFF;
         PRAGMA synchronous = OFF;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -64000;
         PRAGMA mmap_size = 268435456;",
    )
    .ok();
}

/// Helper to extract a string from a Value.
pub fn value_to_string(v: &rusqlite::types::Value) -> Option<String> {
    match v {
        rusqlite::types::Value::Text(s) => Some(s.clone()),
        _ => None,
    }
}

/// Helper to extract an i64 from a Value.
pub fn value_to_i64(v: &rusqlite::types::Value) -> Option<i64> {
    match v {
        rusqlite::types::Value::Integer(n) => Some(*n),
        _ => None,
    }
}
