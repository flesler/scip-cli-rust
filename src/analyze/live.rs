// Heuristics for SCIP symbols that look dead but are live via module or export-alias indirection

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::sql;
use crate::symbols::{extract_leaf_name, is_module_symbol, is_type_or_interface_symbol};

const EXTERNAL_MENTION: &str = r#"
    SELECT 1 FROM mentions m
    JOIN chunks c ON m.chunk_id = c.id
    WHERE m.symbol_id = ? AND m.role != 1 AND c.document_id != ?
    LIMIT 1
"#;

thread_local! {
    static NEW_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[doc(hidden)]
#[allow(dead_code)]
pub fn test_new_count() -> usize {
    NEW_COUNT.with(|count| count.get())
}

#[doc(hidden)]
#[allow(dead_code)]
pub fn test_reset_new_count() {
    NEW_COUNT.with(|count| count.set(0));
}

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

pub fn is_low_signal_dead_file(conn: &rusqlite::Connection, document_id: i64) -> bool {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT gs.symbol
        FROM defn_enclosing_ranges der
        JOIN global_symbols gs ON gs.id = der.symbol_id
        WHERE der.document_id = ?
        "#,
        &[&document_id as &dyn rusqlite::types::ToSql],
    )
    .unwrap_or_default();
    if rows.is_empty() {
        return false;
    }
    for row in rows {
        let symbol = match row.first().and_then(sql::value_to_string) {
            Some(v) => v,
            None => continue,
        };
        if is_module_symbol(&symbol) || is_type_or_interface_symbol(&symbol) {
            continue;
        }
        return false;
    }
    true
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

#[derive(Clone)]
pub struct LiveIndex {
    pub live_module_docs: HashSet<i64>,
    pub live_alias_bases: HashSet<String>,
    pub module_importers: HashMap<i64, i64>,
}

impl LiveIndex {
    pub fn new(conn: &rusqlite::Connection) -> Self {
        NEW_COUNT.with(|count| count.set(count.get() + 1));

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

thread_local! {
    static LIVE_CTX: RefCell<Option<LiveCtx>> = const { RefCell::new(None) };
}

struct LiveCtx {
    conn_key: usize,
    index: LiveIndex,
    depth: u32,
}

fn conn_key(conn: &rusqlite::Connection) -> usize {
    conn as *const rusqlite::Connection as usize
}

pub struct LiveGuard;

impl LiveGuard {
    pub fn bind(conn: &rusqlite::Connection) -> Self {
        let key = conn_key(conn);
        LIVE_CTX.with(|cell| {
            let mut slot = cell.borrow_mut();
            match slot.as_mut() {
                Some(ctx) if ctx.conn_key == key => {
                    ctx.depth += 1;
                }
                _ => {
                    *slot = Some(LiveCtx {
                        conn_key: key,
                        index: LiveIndex::new(conn),
                        depth: 1,
                    });
                }
            }
        });
        LiveGuard
    }
}

impl Drop for LiveGuard {
    fn drop(&mut self) {
        LIVE_CTX.with(|cell| {
            let mut slot = cell.borrow_mut();
            if let Some(ctx) = slot.as_mut() {
                ctx.depth -= 1;
                if ctx.depth == 0 {
                    *slot = None;
                }
            }
        });
    }
}

pub fn bind_live(conn: &rusqlite::Connection) -> LiveGuard {
    LiveGuard::bind(conn)
}

pub fn reset_live(guard: LiveGuard) {
    drop(guard);
}

pub fn live_for(conn: &rusqlite::Connection) -> LiveIndex {
    let key = conn_key(conn);
    LIVE_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            if ctx.conn_key == key {
                return ctx.index.clone();
            }
        }
        LiveIndex::new(conn)
    })
}
