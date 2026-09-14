//! Scaled :memory: DB generator for query benchmarks.

#![allow(dead_code)]

use rand::prelude::*;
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

pub fn scaled_bench_db(seed: u64) -> Connection {
    let mut rng = StdRng::seed_from_u64(seed);
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(ANALYZE_SCHEMA).expect("schema");
    conn.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_documents_path ON documents(relative_path);
        CREATE INDEX IF NOT EXISTS idx_mentions_symbol ON mentions(symbol_id, role);
        CREATE INDEX IF NOT EXISTS idx_mentions_chunk ON mentions(chunk_id);
        CREATE INDEX IF NOT EXISTS idx_der_symbol ON defn_enclosing_ranges(symbol_id);
        CREATE INDEX IF NOT EXISTS idx_der_document ON defn_enclosing_ranges(document_id);
        CREATE INDEX IF NOT EXISTS idx_chunks_document ON chunks(document_id);
    ",
    )
    .expect("indexes");

    let modules: Vec<String> = (0..20).map(|i| format!("src/module{i:02}")).collect();
    let files_per_module = 50;
    let mut all_files = Vec::new();
    for module in &modules {
        for j in 0..files_per_module {
            all_files.push(format!("{module}/file{j:03}.ts"));
        }
    }

    let mut doc_id = 1i64;
    let mut chunk_id = 1i64;
    let mut file_to_doc: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for file_path in &all_files {
        conn.execute(
            "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
            (doc_id, file_path),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 200)",
            (chunk_id, doc_id),
        )
        .unwrap();
        file_to_doc.insert(file_path.clone(), doc_id);
        doc_id += 1;
        chunk_id += 1;
    }

    let mut sym_id = 1i64;
    let mut der_id = 1i64;
    let mut file_symbols: std::collections::HashMap<String, Vec<(i64, String)>> =
        std::collections::HashMap::new();

    for file_path in &all_files {
        let mut syms = Vec::new();
        let doc_id = file_to_doc[file_path];
        let chunk_id = doc_id;
        let file_label = file_path.rsplit('/').next().unwrap_or(file_path);

        for i in 0..10 {
            let symbol =
                format!("scip-typescript npm test 1.0 {file_path}/`{file_label}`/func{i}().");
            conn.execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, &symbol, format!("func{i}")),
            )
            .unwrap();
            conn.execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                (der_id, doc_id, sym_id, i * 20, (i + 1) * 20 - 1),
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                (chunk_id, sym_id),
            )
            .unwrap();
            syms.push((sym_id, symbol));
            sym_id += 1;
            der_id += 1;
        }

        for i in 0..3 {
            let class_name = format!("Class{i}");
            let class_symbol =
                format!("scip-typescript npm test 1.0 {file_path}/`{file_label}`/{class_name}#");
            conn.execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, &class_symbol, &class_name),
            )
            .unwrap();
            conn.execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                (der_id, doc_id, sym_id, 200 + i * 30, 200 + (i + 1) * 30 - 1),
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                (chunk_id, sym_id),
            )
            .unwrap();
            syms.push((sym_id, class_symbol));
            sym_id += 1;
            der_id += 1;

            for j in 0..2 {
                let method_symbol = format!(
                    "scip-typescript npm test 1.0 {file_path}/`{file_label}`/{class_name}#method{j}()."
                );
                conn.execute(
                    "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                    (sym_id, &method_symbol, format!("method{j}")),
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO defn_enclosing_ranges
                    (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                    VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                    (
                        der_id,
                        doc_id,
                        sym_id,
                        200 + i * 30 + j * 10,
                        200 + i * 30 + (j + 1) * 10 - 1,
                    ),
                )
                .unwrap();
                conn.execute(
                    "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                    (chunk_id, sym_id),
                )
                .unwrap();
                syms.push((sym_id, method_symbol));
                sym_id += 1;
                der_id += 1;
            }
        }

        for i in 0..2 {
            let type_symbol =
                format!("scip-typescript npm test 1.0 {file_path}/`{file_label}`/Type{i}#");
            conn.execute(
                "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
                (sym_id, &type_symbol, format!("Type{i}")),
            )
            .unwrap();
            conn.execute(
                "INSERT INTO defn_enclosing_ranges
                (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
                VALUES (?1, ?2, ?3, ?4, 0, ?5, 0)",
                (der_id, doc_id, sym_id, 300 + i * 10, 300 + (i + 1) * 10 - 1),
            )
            .unwrap();
            conn.execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
                (chunk_id, sym_id),
            )
            .unwrap();
            syms.push((sym_id, type_symbol));
            sym_id += 1;
            der_id += 1;
        }

        file_symbols.insert(file_path.clone(), syms);
    }

    let mut hub_sym_ids = Vec::new();
    for (i, hub_file) in all_files.iter().take(5).enumerate() {
        let hub_symbol = format!(
            "scip-typescript npm test 1.0 {hub_file}/`{}`/hubFunc{i}().",
            hub_file.rsplit('/').next().unwrap_or(hub_file)
        );
        conn.execute(
            "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
            (sym_id, &hub_symbol, format!("hubFunc{i}")),
        )
        .unwrap();
        let hub_doc_id = file_to_doc[hub_file];
        conn.execute(
            "INSERT INTO defn_enclosing_ranges
            (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
            VALUES (?1, ?2, ?3, 0, 0, 10, 0)",
            (der_id, hub_doc_id, sym_id),
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
            (hub_doc_id, sym_id),
        )
        .unwrap();
        hub_sym_ids.push(sym_id);
        sym_id += 1;
        der_id += 1;
    }

    for file_path in &all_files {
        let chunk_id = file_to_doc[file_path];
        let num_refs = rng.gen_range(5..=15);

        if rng.gen_bool(0.3) && !hub_sym_ids.is_empty() {
            let hub_sym = hub_sym_ids[rng.gen_range(0..hub_sym_ids.len())];
            conn.execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 0)",
                (chunk_id, hub_sym),
            )
            .unwrap();
        }

        for _ in 0..num_refs {
            let ref_file = &all_files[rng.gen_range(0..all_files.len())];
            if ref_file == file_path {
                continue;
            }
            let ref_syms = &file_symbols[ref_file];
            if ref_syms.is_empty() {
                continue;
            }
            let (ref_sym_id, _) = &ref_syms[rng.gen_range(0..ref_syms.len())];
            conn.execute(
                "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 0)",
                (chunk_id, ref_sym_id),
            )
            .unwrap();
        }
    }

    let num_cycles = rng.gen_range(5..=10);
    for _ in 0..num_cycles {
        let cycle_size = rng.gen_range(2..=4);
        let mut cycle_files = all_files.clone();
        cycle_files.shuffle(&mut rng);
        cycle_files.truncate(cycle_size);
        for i in 0..cycle_size {
            let from_file = &cycle_files[i];
            let to_file = &cycle_files[(i + 1) % cycle_size];
            if let Some((to_sym_id, _)) = file_symbols[to_file].first() {
                let from_chunk_id = file_to_doc[from_file];
                conn.execute(
                    "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 0)",
                    (from_chunk_id, to_sym_id),
                )
                .unwrap();
            }
        }
    }

    // Post-filter noise for analyze pagination benchmarks.
    doc_id = conn
        .query_row("SELECT COALESCE(MAX(id), 0) FROM documents", [], |r| {
            r.get(0)
        })
        .unwrap();
    doc_id += 1;
    chunk_id = conn
        .query_row("SELECT COALESCE(MAX(id), 0) FROM chunks", [], |r| r.get(0))
        .unwrap();
    chunk_id += 1;
    sym_id = conn
        .query_row("SELECT COALESCE(MAX(id), 0) FROM global_symbols", [], |r| {
            r.get(0)
        })
        .unwrap();
    sym_id += 1;
    der_id = conn
        .query_row(
            "SELECT COALESCE(MAX(id), 0) FROM defn_enclosing_ranges",
            [],
            |r| r.get(0),
        )
        .unwrap();
    der_id += 1;

    for i in 0..120 {
        let path = format!("tests/noise/dead{i:03}.ts");
        conn.execute(
            "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
            (doc_id, &path),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 600)",
            (chunk_id, doc_id),
        )
        .unwrap();
        let symbol = format!("scip-typescript npm test 1.0 {path}/`dead{i:03}.ts`/noiseFunc().");
        conn.execute(
            "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
            (sym_id, &symbol, "noiseFunc"),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO defn_enclosing_ranges
            (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
            VALUES (?1, ?2, ?3, 0, 0, 500, 0)",
            (der_id, doc_id, sym_id),
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
            (chunk_id, sym_id),
        )
        .unwrap();
        doc_id += 1;
        chunk_id += 1;
        sym_id += 1;
        der_id += 1;
    }

    for i in 0..80 {
        let path = format!("tests/module_only/mod{i:03}.ts");
        conn.execute(
            "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
            (doc_id, &path),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 10)",
            (chunk_id, doc_id),
        )
        .unwrap();
        let module_symbol = format!("scip-typescript npm test 1.0 {path}/`mod{i:03}.ts`/");
        conn.execute(
            "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
            (sym_id, &module_symbol, "mod"),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO defn_enclosing_ranges
            (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
            VALUES (?1, ?2, ?3, 0, 0, 1, 0)",
            (der_id, doc_id, sym_id),
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
            (chunk_id, sym_id),
        )
        .unwrap();
        doc_id += 1;
        chunk_id += 1;
        sym_id += 1;
        der_id += 1;
    }

    let test_consumer_path = "tests/unit/bench_consumer.ts";
    conn.execute(
        "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
        (doc_id, test_consumer_path),
    )
    .unwrap();
    conn.execute(
        "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 50)",
        (chunk_id, doc_id),
    )
    .unwrap();
    let test_consumer_chunk = chunk_id;
    doc_id += 1;
    chunk_id += 1;

    for i in 0..10 {
        let path = format!("src/module00/a_testonly{i:03}.ts");
        conn.execute(
            "INSERT INTO documents (id, relative_path) VALUES (?1, ?2)",
            (doc_id, &path),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO chunks (id, document_id, start_line, end_line) VALUES (?1, ?2, 0, 20)",
            (chunk_id, doc_id),
        )
        .unwrap();
        let symbol =
            format!("scip-typescript npm test 1.0 {path}/`a_testonly{i:03}.ts`/benchOnly{i}().");
        conn.execute(
            "INSERT INTO global_symbols (id, symbol, display_name) VALUES (?1, ?2, ?3)",
            (sym_id, &symbol, format!("benchOnly{i}")),
        )
        .unwrap();
        conn.execute(
            "INSERT INTO defn_enclosing_ranges
            (id, document_id, symbol_id, start_line, start_char, end_line, end_char)
            VALUES (?1, ?2, ?3, 0, 0, 10, 0)",
            (der_id, doc_id, sym_id),
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 1)",
            (chunk_id, sym_id),
        )
        .unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO mentions (chunk_id, symbol_id, role) VALUES (?1, ?2, 0)",
            (test_consumer_chunk, sym_id),
        )
        .unwrap();
        doc_id += 1;
        chunk_id += 1;
        sym_id += 1;
        der_id += 1;
    }

    conn
}
