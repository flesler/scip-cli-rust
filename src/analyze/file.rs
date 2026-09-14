// Per-file analyze checks — SQL only

use crate::analyze::common::{analyze_noise, collect_until_limit, short_name, SYM_DEF_JOIN};
use crate::analyze::live::{file_has_scip_importers, has_same_file_reference_usage, live_for};
use crate::analyze::sections::{preface_for, Check, Priority, RowBudget};
use crate::sql;

pub fn change_surface(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT gs.symbol, der.start_line, der.end_line,
               COUNT(DISTINCT CASE WHEN ref_d.id != def_d.id THEN ref_d.id END) AS consumers
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        LEFT JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
        LEFT JOIN chunks c ON m.chunk_id = c.id
        LEFT JOIN documents ref_d ON c.document_id = ref_d.id
        WHERE def_d.relative_path = ?
        GROUP BY gs.id
        ORDER BY consumers DESC, der.start_line
        LIMIT ?
        "#,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 4 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let start = sql::value_to_i64(&row[1])?;
            let end = sql::value_to_i64(&row[2])?;
            let consumers = sql::value_to_i64(&row[3])?;
            let risk = if consumers > 10 {
                "high"
            } else if consumers > 0 {
                "medium"
            } else {
                "low"
            };
            Some(format!(
                "{}  {}:{}  consumers={}  risk={}",
                short_name(&symbol),
                start + 1,
                end + 1,
                consumers,
                risk
            ))
        })
        .collect()
}

pub fn unused_imports(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT gs.symbol
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents imp_d ON c.document_id = imp_d.id
        JOIN global_symbols gs ON m.symbol_id = gs.id
        WHERE imp_d.relative_path = ?
          AND m.role = 2
          AND NOT EXISTS (
              SELECT 1
              FROM mentions ref_m
              JOIN chunks ref_c ON ref_m.chunk_id = ref_c.id
              WHERE ref_m.symbol_id = gs.id
                AND ref_m.role NOT IN (1, 2)
                AND ref_c.document_id = imp_d.id
          )
        ORDER BY gs.symbol
        LIMIT ?
        "#,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| row.first().and_then(sql::value_to_string))
        .map(|symbol| short_name(&symbol))
        .collect()
}

pub fn file_consumers(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let rows = sql::query_all(
        conn,
        r#"
        SELECT ref_d.relative_path, COUNT(DISTINCT gs.id) AS symbol_hits
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents ref_d ON c.document_id = ref_d.id
        WHERE def_d.relative_path = ? AND ref_d.id != def_d.id
        GROUP BY ref_d.id
        ORDER BY symbol_hits DESC, ref_d.relative_path
        LIMIT ?
        "#,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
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
            let hits = sql::value_to_i64(&row[1])?;
            Some(format!("{}  symbols={}", path, hits))
        })
        .collect()
}

pub fn unreferenced_in_file(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let live = live_for(conn);
    let sql_str = r#"
        SELECT gs.symbol, der.start_line, der.end_line, def_d.id
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE def_d.relative_path = ?
          AND NOT EXISTS (
              SELECT 1 FROM mentions m
              WHERE m.symbol_id = gs.id AND m.role = 0
          )
          AND NOT EXISTS (
              SELECT 1 FROM mentions m
              JOIN chunks c ON m.chunk_id = c.id
              WHERE m.symbol_id = gs.id AND m.role != 1 AND c.document_id != def_d.id
          )
        ORDER BY der.start_line
    "#;
    let path = relative_path.to_string();
    collect_until_limit(
        limit,
        |page_size, offset| {
            sql::query_all(
                conn,
                &format!("{} LIMIT ? OFFSET ?", sql_str),
                &[
                    &path as &dyn rusqlite::types::ToSql,
                    &(page_size as i64) as &dyn rusqlite::types::ToSql,
                    &(offset as i64) as &dyn rusqlite::types::ToSql,
                ],
            )
            .unwrap_or_default()
        },
        |row| {
            if row.len() < 4 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let start = sql::value_to_i64(&row[1])?;
            let end = sql::value_to_i64(&row[2])?;
            let def_doc_id = sql::value_to_i64(&row[3])?;

            if analyze_noise(relative_path, &symbol, true) {
                return None;
            }
            if live.dead_export_noise(&symbol, def_doc_id) {
                return None;
            }
            Some(format!(
                "{}  {}:{}",
                short_name(&symbol),
                start + 1,
                end + 1
            ))
        },
    )
}

pub fn same_file_only_in_file(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let live = live_for(conn);
    let sql_str = r#"
        SELECT gs.symbol, der.start_line, der.end_line, def_d.id
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE def_d.relative_path = ?
          AND EXISTS (
              SELECT 1 FROM mentions m
              JOIN chunks c ON m.chunk_id = c.id
              WHERE m.symbol_id = gs.id AND m.role = 0 AND c.document_id = def_d.id
          )
          AND NOT EXISTS (
              SELECT 1 FROM mentions m
              JOIN chunks c ON m.chunk_id = c.id
              WHERE m.symbol_id = gs.id AND m.role = 0 AND c.document_id != def_d.id
          )
        ORDER BY der.start_line
    "#;
    let path = relative_path.to_string();
    collect_until_limit(
        limit,
        |page_size, offset| {
            sql::query_all(
                conn,
                &format!("{} LIMIT ? OFFSET ?", sql_str),
                &[
                    &path as &dyn rusqlite::types::ToSql,
                    &(page_size as i64) as &dyn rusqlite::types::ToSql,
                    &(offset as i64) as &dyn rusqlite::types::ToSql,
                ],
            )
            .unwrap_or_default()
        },
        |row| {
            if row.len() < 4 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let start = sql::value_to_i64(&row[1])?;
            let end = sql::value_to_i64(&row[2])?;
            let def_doc_id = sql::value_to_i64(&row[3])?;

            if analyze_noise(relative_path, &symbol, true) {
                return None;
            }
            if live.same_file_export_noise(&symbol, Some(def_doc_id)) {
                return None;
            }
            if !file_has_scip_importers(conn, relative_path, &live, def_doc_id) {
                return None;
            }
            Some(format!(
                "{}  {}:{}",
                short_name(&symbol),
                start + 1,
                end + 1
            ))
        },
    )
}

pub fn dead_in_file(conn: &rusqlite::Connection, relative_path: &str, limit: usize) -> Vec<String> {
    let live = live_for(conn);
    let sql_str = r#"
        SELECT gs.id, gs.symbol, der.start_line, der.end_line, def_d.id
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        WHERE def_d.relative_path = ?
          AND NOT EXISTS (
              SELECT 1
              FROM mentions m
              JOIN chunks c ON m.chunk_id = c.id
              WHERE m.symbol_id = gs.id
                AND m.role != 1
                AND c.document_id != def_d.id
          )
        ORDER BY der.start_line
    "#;
    let path = relative_path.to_string();
    collect_until_limit(
        limit,
        |page_size, offset| {
            sql::query_all(
                conn,
                &format!("{} LIMIT ? OFFSET ?", sql_str),
                &[
                    &path as &dyn rusqlite::types::ToSql,
                    &(page_size as i64) as &dyn rusqlite::types::ToSql,
                    &(offset as i64) as &dyn rusqlite::types::ToSql,
                ],
            )
            .unwrap_or_default()
        },
        |row| {
            if row.len() < 5 {
                return None;
            }
            let sym_id = sql::value_to_i64(&row[0])?;
            let symbol = sql::value_to_string(&row[1])?;
            let start = sql::value_to_i64(&row[2])?;
            let end = sql::value_to_i64(&row[3])?;
            let def_doc_id = sql::value_to_i64(&row[4])?;

            if analyze_noise(relative_path, &symbol, true) {
                return None;
            }
            if has_same_file_reference_usage(conn, sym_id, def_doc_id) {
                return None;
            }
            if live.dead_export_noise(&symbol, def_doc_id) {
                return None;
            }
            Some(format!(
                "{}  {}:{}",
                short_name(&symbol),
                start + 1,
                end + 1
            ))
        },
    )
}

pub fn imports_summary(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let count_row = sql::query_all(
        conn,
        r#"
        SELECT COUNT(DISTINCT m.symbol_id)
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents d ON c.document_id = d.id
        WHERE d.relative_path = ? AND m.role = 2
        "#,
        &[&relative_path as &dyn rusqlite::types::ToSql],
    )
    .unwrap_or_default();
    let total = count_row
        .first()
        .and_then(|row| row.first().and_then(sql::value_to_i64))
        .unwrap_or(0);

    let rows = sql::query_all(
        conn,
        r#"
        SELECT gs.symbol, def_d.relative_path AS from_file
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents imp_d ON c.document_id = imp_d.id
        JOIN global_symbols gs ON m.symbol_id = gs.id
        LEFT JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        LEFT JOIN documents def_d ON der.document_id = def_d.id
        WHERE imp_d.relative_path = ? AND m.role = 2
        ORDER BY gs.symbol
        LIMIT ?
        "#,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    let mut lines = vec![format!("total imports: {}", total)];
    for row in rows {
        if row.len() < 2 {
            continue;
        }
        let symbol = match sql::value_to_string(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let from_file = sql::value_to_string(&row[1]).unwrap_or_else(|| "(external)".to_string());
        lines.push(format!("  {}  from {}", short_name(&symbol), from_file));
    }
    lines
}

pub fn coupling_for(conn: &rusqlite::Connection, relative_path: &str, limit: usize) -> Vec<String> {
    let sql_str = format!(
        r#"
        SELECT other_file, shared FROM (
            SELECT ref_d.relative_path AS other_file,
                   COUNT(DISTINCT gs.id) AS shared
            FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            JOIN documents ref_d ON c.document_id = ref_d.id
            JOIN global_symbols gs ON m.symbol_id = gs.id
            {}
            WHERE m.role != 1 AND def_d.relative_path = ? AND ref_d.relative_path != ?
            GROUP BY ref_d.id
            UNION ALL
            SELECT def_d.relative_path AS other_file,
                   COUNT(DISTINCT gs.id) AS shared
            FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            JOIN documents ref_d ON c.document_id = ref_d.id
            JOIN global_symbols gs ON m.symbol_id = gs.id
            {}
            WHERE m.role != 1 AND ref_d.relative_path = ? AND def_d.relative_path != ?
            GROUP BY def_d.id
        )
        ORDER BY shared DESC, other_file
        LIMIT ?
        "#,
        SYM_DEF_JOIN, SYM_DEF_JOIN
    );
    let rows = sql::query_all(
        conn,
        &sql_str,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
            &relative_path as &dyn rusqlite::types::ToSql,
            &relative_path as &dyn rusqlite::types::ToSql,
            &relative_path as &dyn rusqlite::types::ToSql,
            &(limit as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 2 {
                return None;
            }
            let other = sql::value_to_string(&row[0])?;
            let shared = sql::value_to_i64(&row[1])?;
            Some(format!("{}  shared={}", other, shared))
        })
        .collect()
}

pub fn top_symbol_pressure(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
) -> Vec<String> {
    let cap = limit.min(5);
    let rows = sql::query_all(
        conn,
        r#"
        SELECT gs.id,
               COUNT(DISTINCT CASE WHEN ref_d.id != def_d.id THEN ref_d.id END) AS consumers
        FROM global_symbols gs
        JOIN defn_enclosing_ranges der ON gs.id = der.symbol_id
        JOIN documents def_d ON der.document_id = def_d.id
        LEFT JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
        LEFT JOIN chunks c ON m.chunk_id = c.id
        LEFT JOIN documents ref_d ON c.document_id = ref_d.id
        WHERE def_d.relative_path = ?
        GROUP BY gs.id
        HAVING consumers > 0
        ORDER BY consumers DESC, der.start_line
        LIMIT ?
        "#,
        &[
            &relative_path as &dyn rusqlite::types::ToSql,
            &(cap as i64) as &dyn rusqlite::types::ToSql,
        ],
    )
    .unwrap_or_default();

    let mut lines = Vec::new();
    for row in rows {
        if row.len() < 2 {
            continue;
        }
        let sym_id = match sql::value_to_i64(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let consumers = match sql::value_to_i64(&row[1]) {
            Some(v) => v,
            None => continue,
        };
        let pressure = symbol_pressure(conn, sym_id);
        if !pressure.is_empty() && !pressure[0].starts_with('(') {
            lines.push(format!("consumers={}  {}", consumers, pressure[0]));
        }
    }
    lines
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

pub fn run_all(
    conn: &rusqlite::Connection,
    relative_path: &str,
    limit: usize,
    priorities: Option<&std::collections::HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
    check_keys: Option<&std::collections::HashSet<String>>,
    per_check_limit: Option<usize>,
) -> Vec<crate::analyze::common::Section> {
    let title = format!("({})", relative_path);
    let path = relative_path.to_string();
    let checks = vec![
        Check {
            key: "unreferenced".to_string(),
            priority: Priority::High,
            title: format!("Unreferenced in file {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| unreferenced_in_file(c, &path, l)
            }),
            false_positive_preface: preface_for("unreferenced_in_file"),
        },
        Check {
            key: "dead_in_file".to_string(),
            priority: Priority::High,
            title: format!("Dead exports in file {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| dead_in_file(c, &path, l)
            }),
            false_positive_preface: preface_for("dead_in_file"),
        },
        Check {
            key: "unused_imports".to_string(),
            priority: Priority::High,
            title: format!("Unused imports {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| unused_imports(c, &path, l)
            }),
            false_positive_preface: preface_for("unused_imports"),
        },
        Check {
            key: "same_file_only".to_string(),
            priority: Priority::Medium,
            title: format!("Same-file only {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| same_file_only_in_file(c, &path, l)
            }),
            false_positive_preface: preface_for("same_file_only"),
        },
        Check {
            key: "change_surface".to_string(),
            priority: Priority::Medium,
            title: format!("Change surface {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| change_surface(c, &path, l)
            }),
            false_positive_preface: None,
        },
        Check {
            key: "file_consumers".to_string(),
            priority: Priority::Medium,
            title: format!("File consumers {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| file_consumers(c, &path, l)
            }),
            false_positive_preface: None,
        },
        Check {
            key: "coupling".to_string(),
            priority: Priority::Low,
            title: format!("Coupling partners {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| coupling_for(c, &path, l)
            }),
            false_positive_preface: None,
        },
        Check {
            key: "imports_summary".to_string(),
            priority: Priority::Low,
            title: format!("Imports summary {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| imports_summary(c, &path, l)
            }),
            false_positive_preface: None,
        },
        Check {
            key: "top_symbols".to_string(),
            priority: Priority::Low,
            title: format!("Top symbols (by external consumers) {}", title),
            run: Box::new({
                let path = path.clone();
                move |c, l| top_symbol_pressure(c, &path, l)
            }),
            false_positive_preface: None,
        },
    ];
    let mut local_budget = RowBudget::new(limit);
    let budget_ref = match budget {
        Some(b) => b as &mut RowBudget,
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
