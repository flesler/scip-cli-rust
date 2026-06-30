// Heuristics for SCIP symbols that look dead but are live via module or export-alias indirection

use std::collections::{HashMap, HashSet};

use crate::sql;
use crate::symbols::{extract_leaf_name, is_module_symbol};

const EXTERNAL_MENTION: &str = r#"
    SELECT 1 FROM mentions m
    JOIN chunks c ON m.chunk_id = c.id
    WHERE m.symbol_id = ? AND m.role != 1 AND c.document_id != ?
    LIMIT 1
"#;

pub fn is_export_alias_symbol(symbol: &str) -> bool {
    let tail = symbol.rsplit('/').next().unwrap_or(symbol);
    tail.ends_with("0:") && !tail.contains("().")
}

pub fn export_alias_base(symbol: &str) -> Option<String> {
    if !is_export_alias_symbol(symbol) {
        return None;
    }
    let tail = symbol.rsplit('/').next().unwrap_or(symbol);
    Some(tail[..tail.len() - 2].to_string())
}

pub fn export_value_base(symbol: &str) -> Option<String> {
    if symbol.ends_with("().") {
        let leaf = extract_leaf_name(symbol);
        if !leaf.is_empty() {
            return Some(leaf);
        }
        return None;
    }
    if symbol.ends_with('#') && !symbol.contains("#typeLiteral") {
        let tail = symbol.rsplit('/').next().unwrap_or(symbol);
        if !tail.contains("().") {
            let leaf = extract_leaf_name(symbol);
            if !leaf.is_empty() {
                return Some(leaf);
            }
        }
    }
    None
}

fn def_doc_id_from_symbol(conn: &rusqlite::Connection, symbol: &str) -> Option<i64> {
    let re = regex::Regex::new(r"`([^`]+)`").ok()?;
    let caps = re.captures(symbol)?;
    let filename = caps.get(1)?.as_str();
    let rows = sql::query_all(
        conn,
        "SELECT id FROM documents WHERE relative_path GLOB ? OR relative_path = ? LIMIT 1",
        &[
            &format!("*/{}", filename) as &dyn rusqlite::types::ToSql,
            &filename as &dyn rusqlite::types::ToSql,
        ],
    )
    .ok()?;
    rows.first()
        .and_then(|row| row.first().and_then(sql::value_to_i64))
}

pub struct LiveIndex {
    pub live_module_docs: HashSet<i64>,
    pub live_alias_bases: HashSet<String>,
    pub module_importers: HashMap<i64, i64>,
}

impl LiveIndex {
    pub fn new(conn: &rusqlite::Connection) -> Self {
        let mut index = LiveIndex {
            live_module_docs: HashSet::new(),
            live_alias_bases: HashSet::new(),
            module_importers: HashMap::new(),
        };
        index.build(conn);
        index
    }

    fn build(&mut self, conn: &rusqlite::Connection) {
        let rows = sql::query_all(
            conn,
            r#"
            SELECT der.document_id, COUNT(DISTINCT c.document_id)
            FROM global_symbols gs
            JOIN defn_enclosing_ranges der ON der.symbol_id = gs.id
            JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
            JOIN chunks c ON m.chunk_id = c.id
            WHERE gs.symbol LIKE '%/' AND gs.symbol NOT LIKE '%().'
              AND c.document_id != der.document_id
            GROUP BY der.document_id
            "#,
            &[],
        )
        .unwrap_or_default();

        for row in rows {
            if row.len() >= 2 {
                if let (Some(doc_id), Some(count)) =
                    (sql::value_to_i64(&row[0]), sql::value_to_i64(&row[1]))
                {
                    self.live_module_docs.insert(doc_id);
                    self.module_importers.insert(doc_id, count);
                }
            }
        }

        let sym_rows = sql::query_all(
            conn,
            r#"
            SELECT id, symbol FROM global_symbols
            WHERE symbol LIKE '%0:' AND symbol NOT LIKE '%().'
            "#,
            &[],
        )
        .unwrap_or_default();

        for row in sym_rows {
            if row.len() >= 2 {
                if let (Some(sym_id), Some(symbol)) =
                    (sql::value_to_i64(&row[0]), sql::value_to_string(&row[1]))
                {
                    if let Some(base) = export_alias_base(&symbol) {
                        if let Some(def_doc) = def_doc_id_from_symbol(conn, &symbol) {
                            let has_external = sql::query_one(
                                conn,
                                EXTERNAL_MENTION,
                                &[
                                    &sym_id as &dyn rusqlite::types::ToSql,
                                    &def_doc as &dyn rusqlite::types::ToSql,
                                ],
                            )
                            .ok()
                            .flatten()
                            .is_some();
                            if has_external {
                                self.live_alias_bases.insert(base);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn possibly_live_label(&self, symbol: &str, def_doc_id: i64) -> Option<String> {
        if is_module_symbol(symbol) {
            if !self.live_module_docs.contains(&def_doc_id) {
                return None;
            }
            let count = self.module_importers.get(&def_doc_id).copied().unwrap_or(0);
            return Some(format!("module_import:{}", count));
        }
        if let Some(base) = export_value_base(symbol) {
            if self.live_alias_bases.contains(&base) {
                return Some("export_alias".to_string());
            }
            if self.live_module_docs.contains(&def_doc_id) {
                let count = self.module_importers.get(&def_doc_id).copied().unwrap_or(0);
                return Some(format!("default_export:{}", count));
            }
        }
        None
    }

    pub fn dead_export_noise(&self, symbol: &str, def_doc_id: i64) -> bool {
        self.possibly_live_label(symbol, def_doc_id).is_some() || is_module_symbol(symbol)
    }

    pub fn same_file_export_noise(&self, symbol: &str, def_doc_id: Option<i64>) -> bool {
        if let Some(base) = export_value_base(symbol) {
            if self.live_alias_bases.contains(&base) {
                return true;
            }
            if let Some(doc_id) = def_doc_id {
                if self.live_module_docs.contains(&doc_id) {
                    return true;
                }
            }
        }
        false
    }

    pub fn stale_type_live_noise(&self, symbol: &str, def_doc_id: i64) -> bool {
        if let Some(base) = export_value_base(symbol) {
            if self.live_alias_bases.contains(&base) {
                return true;
            }
        }
        self.live_module_docs.contains(&def_doc_id)
    }
}

pub fn has_same_file_reference_usage(
    conn: &rusqlite::Connection,
    symbol_id: i64,
    def_doc_id: i64,
) -> bool {
    sql::query_one(
        conn,
        r#"
        SELECT 1 FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        WHERE m.symbol_id = ? AND m.role = 0 AND c.document_id = ?
        LIMIT 1
        "#,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &def_doc_id as &dyn rusqlite::types::ToSql,
        ],
    )
    .ok()
    .flatten()
    .is_some()
}

/// Non-definition mention in the defining file (in-file callers).
pub fn has_same_file_usage_mention(
    conn: &rusqlite::Connection,
    symbol_id: i64,
    def_doc_id: i64,
) -> bool {
    sql::query_one(
        conn,
        r#"
        SELECT 1 FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        WHERE m.symbol_id = ? AND c.document_id = ? AND m.role != 1
        LIMIT 1
        "#,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &def_doc_id as &dyn rusqlite::types::ToSql,
        ],
    )
    .ok()
    .flatten()
    .is_some()
}

pub fn file_has_scip_importers(
    conn: &rusqlite::Connection,
    relative_path: &str,
    live: &LiveIndex,
    def_doc_id: i64,
) -> bool {
    if live.live_module_docs.contains(&def_doc_id) {
        return true;
    }
    let symbols = match crate::queries::get_file_symbols(conn, relative_path, None) {
        Ok(s) => s,
        Err(_) => return false,
    };
    if symbols.is_empty() {
        return false;
    }
    let symbol_ids: Vec<i64> = symbols.iter().map(|(id, _, _, _, _)| *id).collect();
    match crate::queries::get_importer_paths(conn, &symbol_ids, relative_path, None) {
        Ok(paths) => !paths.is_empty(),
        Err(_) => false,
    }
}
