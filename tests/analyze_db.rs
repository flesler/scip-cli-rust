//! In-memory SCIP-like database builder for analyze tests.
#![allow(dead_code)]

use rusqlite::Connection;

const ANALYZE_SCHEMA: &str = "
CREATE TABLE documents (
    id INTEGER PRIMARY KEY,
    relative_path TEXT NOT NULL UNIQUE
);
CREATE TABLE chunks (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL
);
CREATE TABLE global_symbols (
    id INTEGER PRIMARY KEY,
    symbol TEXT NOT NULL UNIQUE,
    display_name TEXT,
    kind INTEGER
);
CREATE TABLE mentions (
    chunk_id INTEGER NOT NULL,
    symbol_id INTEGER NOT NULL,
    role INTEGER NOT NULL,
    PRIMARY KEY (chunk_id, symbol_id, role)
);
CREATE TABLE defn_enclosing_ranges (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL,
    symbol_id INTEGER NOT NULL,
    start_line INTEGER NOT NULL,
    start_char INTEGER NOT NULL DEFAULT 0,
    end_line INTEGER NOT NULL,
    end_char INTEGER NOT NULL DEFAULT 0
);
";

pub struct AnalyzeDbBuilder {
    conn: Connection,
    next_doc: i64,
    next_chunk: i64,
    next_sym: i64,
    next_der: i64,
}

impl Default for AnalyzeDbBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalyzeDbBuilder {
    pub fn new() -> Self {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(ANALYZE_SCHEMA).expect("schema");
        Self {
            conn,
            next_doc: 1,
            next_chunk: 1,
            next_sym: 1,
            next_der: 1,
        }
    }

    pub fn finish(self) -> Connection {
        self.conn
    }

    pub fn add_file(&mut self, path: &str) -> (i64, i64) {
        let doc_id = self.next_doc;
        self.next_doc += 1;
        let chunk_id = self.next_chunk;
        self.next_chunk += 1;
        self.conn
            .execute(
                "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
                (doc_id, path),
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 200)",
                (chunk_id, doc_id),
            )
            .unwrap();
        (doc_id, chunk_id)
    }

    fn ensure_file(&mut self, path: &str) -> (i64, i64) {
        let doc_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM documents WHERE relative_path = ?1",
                [path],
                |row| row.get(0),
            )
            .ok();
        if let Some(doc_id) = doc_id {
            let chunk_id: i64 = self
                .conn
                .query_row(
                    "SELECT id FROM chunks WHERE document_id = ?1 LIMIT 1",
                    [doc_id],
                    |row| row.get(0),
                )
                .unwrap();
            return (doc_id, chunk_id);
        }
        self.add_file(path)
    }

    pub fn define(&mut self, path: &str, name: &str, start: i64, end: i64) -> i64 {
        let (doc_id, chunk_id) = self.ensure_file(path);
        let sym_id = self.next_sym;
        self.next_sym += 1;
        let file_label = path.rsplit('/').next().unwrap_or(path);
        let symbol =
            if name.chars().next().is_some_and(|c| c.is_uppercase()) && !name.ends_with("()") {
                format!("scip-typescript npm test 1.0 {path}/`{file_label}`/{name}#")
            } else {
                format!("scip-typescript npm test 1.0 {path}/`{file_label}`/{name}().")
            };
        self.conn
            .execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, symbol, name),
            )
            .unwrap();
        let der_id = self.next_der;
        self.next_der += 1;
        self.conn
            .execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                (der_id, doc_id, sym_id, start, end),
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                (chunk_id, sym_id),
            )
            .unwrap();
        sym_id
    }

    pub fn define_type(&mut self, path: &str, name: &str, start: i64, end: i64) -> i64 {
        let (doc_id, chunk_id) = self.ensure_file(path);
        let sym_id = self.next_sym;
        self.next_sym += 1;
        let file_label = path.rsplit('/').next().unwrap_or(path);
        let symbol = format!("scip-typescript npm test 1.0 {path}/`{file_label}`/{name}#");
        self.conn
            .execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, symbol, name),
            )
            .unwrap();
        let der_id = self.next_der;
        self.next_der += 1;
        self.conn
            .execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                (der_id, doc_id, sym_id, start, end),
            )
            .unwrap();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                (chunk_id, sym_id),
            )
            .unwrap();
        sym_id
    }

    pub fn define_module(&mut self, path: &str) -> i64 {
        let (doc_id, _) = self.ensure_file(path);
        let sym_id = self.next_sym;
        self.next_sym += 1;
        let file_label = path.rsplit('/').next().unwrap_or(path);
        let symbol = format!("scip-typescript npm test 1.0 {path}/`{file_label}`/");
        self.conn
            .execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, symbol, file_label),
            )
            .unwrap();
        let der_id = self.next_der;
        self.next_der += 1;
        self.conn
            .execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, 0, 0, 200, 0)",
                (der_id, doc_id, sym_id),
            )
            .unwrap();
        sym_id
    }

    pub fn reference(&mut self, from_path: &str, to_sym_id: i64) {
        let (_, chunk_id) = self.ensure_file(from_path);
        self.conn
            .execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 0)",
                (chunk_id, to_sym_id),
            )
            .unwrap();
    }

    pub fn import_symbol(&mut self, into_path: &str, sym_id: i64) {
        let (_, chunk_id) = self.ensure_file(into_path);
        self.conn
            .execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 2)",
                (chunk_id, sym_id),
            )
            .unwrap();
    }
}

pub fn mini_codebase_db() -> Connection {
    let mut b = AnalyzeDbBuilder::new();
    let greet_sym = b.define("src/lib.ts", "greet", 0, 10);
    b.define("src/lib.ts", "Orphan", 0, 10);
    let same_file = b.define("src/lib.ts", "sameFileHelper", 0, 10);
    b.reference("src/lib.ts", same_file);
    let bar = b.define("src/lib.ts", "Bar", 0, 10);
    let unused = b.define("src/dead.ts", "deadFn", 0, 10);
    let test_only = b.define("src/lib.ts", "testOnlyFn", 0, 10);
    let module_used = b.define("src/lib.ts", "moduleUsed", 0, 10);
    b.reference("src/lib.ts", module_used);
    b.define("src/consumer.ts", "message", 0, 10);
    b.reference("src/consumer.ts", greet_sym);
    b.reference("src/consumer.ts", bar);
    b.import_symbol("src/consumer.ts", greet_sym);
    b.import_symbol("src/importer.ts", unused);
    b.add_file("tests/harness.ts");
    b.reference("tests/harness.ts", test_only);
    b.reference("tests/harness.ts", module_used);

    let sym_x = b.define("src/cycle/a.ts", "alpha", 0, 10);
    let sym_y = b.define("src/cycle/b.ts", "beta", 0, 10);
    b.reference("src/cycle/a.ts", sym_y);
    b.reference("src/cycle/b.ts", sym_x);

    let stale = b.define("src/types.ts", "StaleType", 0, 10);
    b.reference("src/only.ts", stale);

    b.finish()
}
