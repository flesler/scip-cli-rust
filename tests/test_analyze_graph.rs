use rusqlite::Connection;
use scip_cli::analyze::graph::{fetch_file_edges, find_longer_cycles};
use scip_cli::sql::initialize_schema;

fn setup_test_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    initialize_schema(&conn).unwrap();
    conn
}

fn insert_document(conn: &Connection, id: i64, path: &str) {
    conn.execute(
        "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
        rusqlite::params![id, path],
    )
    .unwrap();
}

fn insert_symbol(conn: &Connection, id: i64, symbol: &str, display_name: &str, kind: i64) {
    conn.execute(
        "INSERT INTO global_symbols (id, symbol, display_name, kind) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, symbol, display_name, kind],
    )
    .unwrap();
}

fn insert_chunk(conn: &Connection, id: i64, document_id: i64, start_line: i64, end_line: i64) {
    conn.execute(
        "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, document_id, start_line, end_line],
    )
    .unwrap();
}

fn insert_mention(conn: &Connection, chunk_id: i64, symbol_id: i64, role: i64) {
    conn.execute(
        "INSERT INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, ?3)",
        rusqlite::params![chunk_id, symbol_id, role],
    )
    .unwrap();
}

fn insert_defn_range(
    conn: &Connection,
    id: i64,
    document_id: i64,
    symbol_id: i64,
    start_line: i64,
    start_char: i64,
    end_line: i64,
    end_char: i64,
) {
    conn.execute(
        "INSERT INTO defn_enclosing_ranges (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![id, document_id, symbol_id, start_line, start_char, end_line, end_char],
    ).unwrap();
}

#[test]
fn test_three_node_cycle() {
    let edges = vec![
        ("a.ts".to_string(), "b.ts".to_string()),
        ("b.ts".to_string(), "c.ts".to_string()),
        ("c.ts".to_string(), "a.ts".to_string()),
    ];
    let cycles = find_longer_cycles(&edges, 8, 10);
    assert_eq!(cycles.len(), 1);
    assert!(cycles[0].contains(&"a.ts".to_string()));
    assert!(cycles[0].contains(&"b.ts".to_string()));
    assert!(cycles[0].contains(&"c.ts".to_string()));
}

#[test]
fn test_two_node_skipped() {
    let edges = vec![
        ("a.ts".to_string(), "b.ts".to_string()),
        ("b.ts".to_string(), "a.ts".to_string()),
    ];
    let cycles = find_longer_cycles(&edges, 8, 10);
    assert!(cycles.is_empty());
}

#[test]
fn test_fetch_file_edges() {
    let conn = setup_test_db();

    // Create two files
    insert_document(&conn, 1, "file1.ts");
    insert_document(&conn, 2, "file2.ts");

    // Create symbols
    insert_symbol(
        &conn,
        1,
        "scip-typescript npm test 1.0 file1.ts/symbol1()",
        "symbol1",
        12,
    );
    insert_symbol(
        &conn,
        2,
        "scip-typescript npm test 1.0 file2.ts/symbol2()",
        "symbol2",
        12,
    );

    // Create chunks
    insert_chunk(&conn, 1, 1, 0, 10);
    insert_chunk(&conn, 2, 2, 0, 10);

    // file1.ts references symbol2 (defined in file2.ts)
    insert_mention(&conn, 1, 2, 0);

    // file2.ts references symbol1 (defined in file1.ts)
    insert_mention(&conn, 2, 1, 0);

    // Define where symbols are located
    insert_defn_range(&conn, 1, 1, 1, 0, 0, 10, 0);
    insert_defn_range(&conn, 2, 2, 2, 0, 0, 10, 0);

    let edges = fetch_file_edges(&conn);
    assert_eq!(edges.len(), 2);
    assert!(edges.contains(&("file1.ts".to_string(), "file2.ts".to_string())));
    assert!(edges.contains(&("file2.ts".to_string(), "file1.ts".to_string())));
}

#[test]
fn test_no_self_references() {
    let conn = setup_test_db();

    // Create one file
    insert_document(&conn, 1, "file1.ts");

    // Create symbol
    insert_symbol(
        &conn,
        1,
        "scip-typescript npm test 1.0 file1.ts/symbol1()",
        "symbol1",
        12,
    );

    // Create chunk
    insert_chunk(&conn, 1, 1, 0, 10);

    // file1.ts references its own symbol (should not create edge)
    insert_mention(&conn, 1, 1, 0);

    // Define where symbol is located
    insert_defn_range(&conn, 1, 1, 1, 0, 0, 10, 0);

    let edges = fetch_file_edges(&conn);
    assert!(edges.is_empty());
}
