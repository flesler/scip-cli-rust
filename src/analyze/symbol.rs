// Per-symbol analyze checks — SQL only

use crate::analyze::common::short_name;
use crate::analyze::sections::{Check, Priority, RowBudget};
use crate::sql;
use crate::symbols::infer_kind;

pub fn affected(conn: &rusqlite::Connection, symbol_id: i64, limit: usize) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        WITH RECURSIVE propagation(symbol_id, depth) AS (
            SELECT ?, 0
            UNION ALL
            SELECT der.symbol_id, p.depth + 1
            FROM propagation p
            JOIN mentions m ON m.symbol_id = p.symbol_id AND m.role != 1
            JOIN chunks c ON m.chunk_id = c.id
            JOIN documents consumer_doc ON c.document_id = consumer_doc.id
            JOIN defn_enclosing_ranges der ON der.document_id = consumer_doc.id
            WHERE p.depth < 5 AND der.symbol_id != p.symbol_id
        )
        SELECT DISTINCT gs.symbol, def_d.relative_path, p.depth
        FROM propagation p
        JOIN global_symbols gs ON gs.id = p.symbol_id
        JOIN defn_enclosing_ranges der ON der.symbol_id = gs.id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE p.depth > 0
        ORDER BY p.depth, def_d.relative_path, gs.symbol
        LIMIT ?
        "#,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 3 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let path = sql::value_to_string(&row[1])?;
            let depth = sql::value_to_i64(&row[2])?;
            Some(format!(
                "depth={}  {}  ({})",
                depth,
                short_name(&symbol),
                path
            ))
        })
        .collect()
}

pub fn consumer_files(conn: &rusqlite::Connection, symbol_id: i64, limit: usize) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT ref_d.relative_path, COUNT(*) AS ref_count
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents ref_d ON c.document_id = ref_d.id
        JOIN defn_enclosing_ranges der ON m.symbol_id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE m.symbol_id = ? AND m.role != 1 AND ref_d.id != def_d.id
        GROUP BY ref_d.id
        ORDER BY ref_count DESC, ref_d.relative_path
        LIMIT ?
        "#,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 2 {
                return None;
            }
            let path = sql::value_to_string(&row[0])?;
            let count = sql::value_to_i64(&row[1])?;
            Some(format!("{}  refs={}", path, count))
        })
        .collect()
}

pub fn symbol_pressure(conn: &rusqlite::Connection, symbol_id: i64) -> Vec<String> {
    let row = sql::query_one(
        conn,
        r#"
        WITH target AS (
            SELECT gs.id, gs.symbol, der.document_id, der.start_line, der.end_line
            FROM global_symbols gs
            JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
            WHERE gs.id = ?
        ),
        fan_in AS (
            SELECT COUNT(DISTINCT ref_d.id) AS n
            FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            JOIN documents ref_d ON c.document_id = ref_d.id
            JOIN target t ON m.symbol_id = t.id
            WHERE m.role != 1 AND ref_d.id != t.document_id
        ),
        fan_out AS (
            SELECT COUNT(DISTINCT m.symbol_id) AS n
            FROM target t
            JOIN chunks c ON c.document_id = t.document_id
            JOIN mentions m ON m.chunk_id = c.id AND m.role NOT IN (1, 2)
            JOIN defn_enclosing_ranges callee ON m.symbol_id = callee.symbol_id
            WHERE callee.document_id != t.document_id
        )
        SELECT t.symbol, t.end_line - t.start_line + 1, fan_in.n, fan_out.n
        FROM target t, fan_in, fan_out
        "#,
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )
    .ok()
    .flatten();

    if row.is_none() {
        return vec!["(symbol not found)".to_string()];
    }
    let row = row.unwrap();
    if row.len() < 4 {
        return vec!["(symbol not found)".to_string()];
    }
    let symbol = match sql::value_to_string(&row[0]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let loc = match sql::value_to_i64(&row[1]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let fan_in = match sql::value_to_i64(&row[2]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let fan_out = match sql::value_to_i64(&row[3]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    vec![format!(
        "{}  loc={}  fan_in={}  fan_out={}  pressure={}",
        short_name(&symbol),
        loc,
        fan_in,
        fan_out,
        fan_in * fan_out
    )]
}

pub fn dependencies(conn: &rusqlite::Connection, symbol_id: i64, limit: usize) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT DISTINCT gs.symbol, callee_d.relative_path
        FROM global_symbols target_gs
        JOIN defn_enclosing_ranges target_der ON target_gs.id = target_der.symbol_id
        JOIN chunks c ON c.document_id = target_der.document_id
        JOIN mentions m ON m.chunk_id = c.id AND m.role NOT IN (1, 2)
        JOIN global_symbols gs ON m.symbol_id = gs.id
        JOIN defn_enclosing_ranges callee_def ON callee_def.symbol_id = gs.id
        JOIN documents callee_d ON callee_def.document_id = callee_d.id
        WHERE target_gs.id = ? AND callee_d.id != target_der.document_id
        ORDER BY callee_d.relative_path, gs.symbol
        LIMIT ?
        "#,
        &[
            &symbol_id as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 2 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let path = sql::value_to_string(&row[1])?;
            Some(format!("{}  ({})", short_name(&symbol), path))
        })
        .collect()
}

pub fn def_context(conn: &rusqlite::Connection, symbol_id: i64) -> Vec<String> {
    let row = sql::query_one(
        conn,
        r#"
        SELECT gs.symbol, gs.display_name, def_d.relative_path,
               der.start_line, der.end_line
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE gs.id = ?
        "#,
        &[&symbol_id as &dyn rusqlite::types::ToSql],
    )
    .ok()
    .flatten();

    if row.is_none() {
        return vec!["(symbol not found)".to_string()];
    }
    let row = row.unwrap();
    if row.len() < 5 {
        return vec!["(symbol not found)".to_string()];
    }
    let symbol = match sql::value_to_string(&row[0]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let display_name = sql::value_to_string(&row[1]).unwrap_or_else(|| "-".to_string());
    let path = match sql::value_to_string(&row[2]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let start = match sql::value_to_i64(&row[3]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };
    let end = match sql::value_to_i64(&row[4]) {
        Some(v) => v,
        None => return vec!["(symbol not found)".to_string()],
    };

    let kind = infer_kind(&symbol).as_str();
    let members = sql::query_one(
        conn,
        r#"
        SELECT COUNT(*) FROM global_symbols gs
        WHERE gs.symbol LIKE ? AND gs.symbol != ?
        "#,
        &[
            &format!("{}%", symbol) as &dyn rusqlite::types::ToSql,
            &symbol as &dyn rusqlite::types::ToSql,
        ],
    )
    .ok()
    .flatten();
    let member_count = members
        .and_then(|row| row.first().and_then(sql::value_to_i64))
        .unwrap_or(0);

    vec![
        format!("name={}  kind={}", short_name(&symbol), kind),
        format!("file={}  lines={}:{}", path, start + 1, end + 1),
        format!("display_name={}  members≈{}", display_name, member_count),
    ]
}

pub fn run_all(
    conn: &rusqlite::Connection,
    symbol_id: i64,
    limit: usize,
    priorities: Option<&std::collections::HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
    check_keys: Option<&std::collections::HashSet<String>>,
    per_check_limit: Option<usize>,
) -> Vec<crate::analyze::common::Section> {
    let checks = vec![
        Check {
            key: "consumer_files".to_string(),
            priority: Priority::High,
            title: "[high] Consumer files (direct)".to_string(),
            run: Box::new(move |c, l| consumer_files(c, symbol_id, l)),
            false_positive_preface: None,
        },
        Check {
            key: "dependencies".to_string(),
            priority: Priority::High,
            title: "[high] Dependencies (cross-file)".to_string(),
            run: Box::new(move |c, l| dependencies(c, symbol_id, l)),
            false_positive_preface: None,
        },
        Check {
            key: "affected".to_string(),
            priority: Priority::Low,
            title: "[low] Affected (transitive, coarse)".to_string(),
            run: Box::new(move |c, l| affected(c, symbol_id, l)),
            false_positive_preface: None,
        },
        Check {
            key: "symbol_pressure".to_string(),
            priority: Priority::Low,
            title: "[low] Symbol pressure (loc x fan metrics)".to_string(),
            run: Box::new(move |c, _l| symbol_pressure(c, symbol_id)),
            false_positive_preface: None,
        },
        Check {
            key: "def_context".to_string(),
            priority: Priority::Low,
            title: "[low] Definition context".to_string(),
            run: Box::new(move |c, _l| def_context(c, symbol_id)),
            false_positive_preface: None,
        },
    ];
    let mut local_budget = RowBudget::new(limit);
    let budget_ref = match budget {
        Some(b) => b,
        None => &mut local_budget,
    };
    crate::analyze::sections::run_checks(
        checks,
        conn,
        limit,
        priorities,
        Some(budget_ref),
        check_keys,
        per_check_limit,
    )
}
