// Project-wide analyze checks — SQL only

use crate::analyze::common::{
    analyze_noise, cycle_path_noise, file_pair_noise, is_generated_analyze_path, is_test_path,
    short_name, stale_type_noise, Section, SYM_DEF_JOIN,
};
use crate::analyze::graph::{fetch_file_edges, find_longer_cycles, FILE_EDGES_SQL};
use crate::analyze::live::{
    file_has_scip_importers, has_same_file_reference_usage, has_same_file_usage_mention, LiveIndex,
};
use crate::analyze::sections::{run_checks, Check, Priority, RowBudget};
use crate::paths::{path_filter_sql, path_filter_sql_any, path_in_scope};
use crate::sql;
use crate::symbols::is_module_symbol;

fn cycle_touches_scope(cycle_line: &str, scope: &str) -> bool {
    use std::sync::LazyLock;
    static RE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\s<->\s|\s->\s").unwrap());
    RE.split(cycle_line).any(|part| {
        let part = part.trim();
        !part.is_empty() && path_in_scope(part, Some(scope))
    })
}

pub fn bottlenecks(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        WITH fan_in AS (
            SELECT gs.id AS symbol_id,
                   COUNT(DISTINCT ref_d.id) AS fan_in
            FROM global_symbols gs
            {}
            JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
            JOIN chunks c ON m.chunk_id = c.id
            JOIN documents ref_d ON c.document_id = ref_d.id
            WHERE ref_d.id != def_d.id
            GROUP BY gs.id
        ),
        fan_out AS (
            SELECT der.symbol_id,
                   COUNT(DISTINCT m.symbol_id) AS fan_out
            FROM defn_enclosing_ranges der
            JOIN documents def_doc ON der.document_id = def_doc.id
            JOIN chunks c ON c.document_id = def_doc.id
            JOIN mentions m ON m.chunk_id = c.id AND m.role NOT IN (1, 2)
            JOIN defn_enclosing_ranges callee_def ON m.symbol_id = callee_def.symbol_id
            JOIN documents callee_doc ON callee_def.document_id = callee_doc.id
            WHERE callee_doc.id != def_doc.id
            GROUP BY der.symbol_id
        )
        SELECT gs.symbol, def_d.relative_path, fi.fan_in, fo.fan_out,
               sym_def.end_line - sym_def.start_line + 1 AS loc,
               fi.fan_in * fo.fan_out AS score
        FROM global_symbols gs
        {}
        JOIN fan_in fi ON fi.symbol_id = gs.id
        JOIN fan_out fo ON fo.symbol_id = gs.id
        WHERE fi.fan_in >= 1 AND fo.fan_out >= 1{}
        ORDER BY score DESC, fi.fan_in DESC
        LIMIT ?
        "#,
        SYM_DEF_JOIN, SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 6 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let path = sql::value_to_string(&row[1])?;
            let fan_in = sql::value_to_i64(&row[2])?;
            let fan_out = sql::value_to_i64(&row[3])?;
            let loc = sql::value_to_i64(&row[4])?;
            let score = sql::value_to_i64(&row[5])?;
            if analyze_noise(&path, &symbol, include_tests) || is_module_symbol(&symbol) {
                return None;
            }
            Some(format!(
                "{}  score={}  loc={}  fan_in={}  fan_out={}  ({})",
                short_name(&symbol),
                score,
                loc,
                fan_in,
                fan_out,
                path
            ))
        })
        .take(limit)
        .collect()
}

pub fn hotspots(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        SELECT gs.symbol, def_d.relative_path,
               COUNT(*) AS ref_count,
               COUNT(DISTINCT ref_d.id) AS file_count
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents ref_d ON c.document_id = ref_d.id
        JOIN global_symbols gs ON m.symbol_id = gs.id
        {}
        WHERE m.role != 1{}
        GROUP BY gs.id
        ORDER BY ref_count DESC
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 4 {
                return None;
            }
            let symbol = sql::value_to_string(&row[0])?;
            let path = sql::value_to_string(&row[1])?;
            let ref_count = sql::value_to_i64(&row[2])?;
            let file_count = sql::value_to_i64(&row[3])?;
            if analyze_noise(&path, &symbol, include_tests) || is_module_symbol(&symbol) {
                return None;
            }
            Some(format!(
                "{}  refs={}  files={}  ({})",
                short_name(&symbol),
                ref_count,
                file_count,
                path
            ))
        })
        .take(limit)
        .collect()
}

pub fn cycles(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let cap = limit * 5;
    let sql_str = format!(
        r#"
        WITH edges AS ({} AND {})
        SELECT e1.from_file || ' <-> ' || e1.to_file
        FROM edges e1
        JOIN edges e2 ON e1.from_file = e2.to_file AND e1.to_file = e2.from_file
        WHERE e1.from_file < e1.to_file
        ORDER BY 1
        LIMIT ?
        "#,
        FILE_EDGES_SQL,
        crate::symbols::cycle_runtime_edge_sql("gs.symbol")
    );
    let rows = sql::query_all(
        conn,
        &sql_str,
        &[&(cap as i64) as &dyn rusqlite::types::ToSql],
    )
    .unwrap_or_default();
    let mut lines: Vec<String> = rows
        .into_iter()
        .filter_map(|row| row.first().and_then(sql::value_to_string))
        .filter(|line| !cycle_path_noise(line, include_tests))
        .collect();

    let longer = find_longer_cycles(&fetch_file_edges(conn), 8, cap);
    for path in longer {
        if !lines.contains(&path) && !cycle_path_noise(&path, include_tests) {
            lines.push(path);
        }
    }

    if let Some(scope) = scope {
        lines.retain(|line| cycle_touches_scope(line, scope));
    }

    lines.truncate(limit);
    lines
}

fn format_dead_export_rows(
    conn: &rusqlite::Connection,
    rows: Vec<Vec<rusqlite::types::Value>>,
    live: &LiveIndex,
    include_tests: bool,
    limit: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    for row in rows {
        if row.len() < 5 {
            continue;
        }
        let symbol_id = match sql::value_to_i64(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let symbol = match sql::value_to_string(&row[1]) {
            Some(v) => v,
            None => continue,
        };
        let path = match sql::value_to_string(&row[2]) {
            Some(v) => v,
            None => continue,
        };
        let loc = match sql::value_to_i64(&row[3]) {
            Some(v) => v,
            None => continue,
        };
        let def_doc_id = match sql::value_to_i64(&row[4]) {
            Some(v) => v,
            None => continue,
        };

        if analyze_noise(&path, &symbol, include_tests) {
            continue;
        }
        if has_same_file_reference_usage(conn, symbol_id, def_doc_id) {
            continue;
        }
        if has_same_file_usage_mention(conn, symbol_id, def_doc_id) {
            continue;
        }
        if live.dead_export_noise(&symbol, def_doc_id) {
            continue;
        }
        lines.push(format!("{}  loc={}  ({})", short_name(&symbol), loc, path));
        if lines.len() >= limit {
            break;
        }
    }
    lines
}

pub fn stale_types(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        SELECT gs.id, gs.symbol, def_d.relative_path, def_d.id,
               COUNT(DISTINCT CASE WHEN ref_d.id != def_d.id THEN ref_d.id END) AS consumers
        FROM global_symbols gs
        {}
        LEFT JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
        LEFT JOIN chunks c ON m.chunk_id = c.id
        LEFT JOIN documents ref_d ON c.document_id = ref_d.id
        WHERE gs.symbol LIKE '%#'
          AND gs.symbol NOT LIKE '%().'
          AND gs.symbol NOT LIKE '%#typeLiteral%'{}
        GROUP BY gs.id
        HAVING consumers = 0
        ORDER BY consumers ASC, def_d.relative_path
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    let live = LiveIndex::new(conn);
    let mut lines = Vec::new();
    for row in rows {
        if row.len() < 5 {
            continue;
        }
        let sym_id = match sql::value_to_i64(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let symbol = match sql::value_to_string(&row[1]) {
            Some(v) => v,
            None => continue,
        };
        let path = match sql::value_to_string(&row[2]) {
            Some(v) => v,
            None => continue,
        };
        let def_doc_id = match sql::value_to_i64(&row[3]) {
            Some(v) => v,
            None => continue,
        };
        let consumers = match sql::value_to_i64(&row[4]) {
            Some(v) => v,
            None => continue,
        };

        if analyze_noise(&path, &symbol, include_tests) {
            continue;
        }
        if stale_type_noise(&path, &symbol, consumers) {
            continue;
        }
        if consumers == 0 && has_same_file_reference_usage(conn, sym_id, def_doc_id) {
            continue;
        }
        if live.stale_type_live_noise(&symbol, def_doc_id) {
            continue;
        }
        lines.push(format!(
            "{}  consumers={}  ({})",
            short_name(&symbol),
            consumers,
            path
        ));
        if lines.len() >= limit {
            break;
        }
    }
    lines
}

pub fn unreferenced_symbols(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        SELECT gs.id, gs.symbol, def_d.relative_path,
               sym_def.end_line - sym_def.start_line + 1 AS loc,
               def_d.id
        FROM global_symbols gs
        {}
        WHERE NOT EXISTS (
            SELECT 1 FROM mentions m
            WHERE m.symbol_id = gs.id AND m.role = 0
        )
        AND NOT EXISTS (
            SELECT 1 FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            WHERE m.symbol_id = gs.id AND m.role != 1 AND c.document_id != def_d.id
        ){}
        ORDER BY loc DESC, def_d.relative_path
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();
    format_dead_export_rows(conn, rows, &LiveIndex::new(conn), include_tests, limit)
}

pub fn same_file_only(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let live = LiveIndex::new(conn);
    let sql_str = format!(
        r#"
        SELECT gs.symbol, def_d.relative_path,
               sym_def.end_line - sym_def.start_line + 1 AS loc,
               def_d.id
        FROM global_symbols gs
        {}
        WHERE EXISTS (
            SELECT 1 FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            WHERE m.symbol_id = gs.id AND m.role = 0 AND c.document_id = def_d.id
        )
        AND NOT EXISTS (
            SELECT 1 FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            WHERE m.symbol_id = gs.id AND m.role = 0 AND c.document_id != def_d.id
        ){}
        ORDER BY loc DESC, def_d.relative_path
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    let mut lines = Vec::new();
    for row in rows {
        if row.len() < 4 {
            continue;
        }
        let symbol = match sql::value_to_string(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let path = match sql::value_to_string(&row[1]) {
            Some(v) => v,
            None => continue,
        };
        let loc = match sql::value_to_i64(&row[2]) {
            Some(v) => v,
            None => continue,
        };
        let def_doc_id = match sql::value_to_i64(&row[3]) {
            Some(v) => v,
            None => continue,
        };

        if analyze_noise(&path, &symbol, include_tests) {
            continue;
        }
        if live.same_file_export_noise(&symbol, Some(def_doc_id)) {
            continue;
        }
        if !file_has_scip_importers(conn, &path, &live, def_doc_id) {
            continue;
        }
        lines.push(format!("{}  loc={}  ({})", short_name(&symbol), loc, path));
        if lines.len() >= limit {
            break;
        }
    }
    lines
}

pub fn symbols_test_only_consumers(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    if include_tests {
        return vec![];
    }
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        SELECT gs.symbol, def_d.relative_path,
               GROUP_CONCAT(DISTINCT ref_d.relative_path) AS consumer_paths
        FROM global_symbols gs
        {}
        JOIN mentions m ON m.symbol_id = gs.id AND m.role != 1
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents ref_d ON c.document_id = ref_d.id
        WHERE ref_d.id != def_d.id{}
          AND NOT EXISTS (
              SELECT 1 FROM mentions m2
              JOIN chunks c2 ON m2.chunk_id = c2.id
              WHERE m2.symbol_id = gs.id AND m2.role = 0 AND c2.document_id = def_d.id
          )
        GROUP BY gs.id
        HAVING COUNT(DISTINCT ref_d.id) > 0
        ORDER BY def_d.relative_path, gs.symbol
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 10) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    let mut lines = Vec::new();
    for row in rows {
        if row.len() < 3 {
            continue;
        }
        let symbol = match sql::value_to_string(&row[0]) {
            Some(v) => v,
            None => continue,
        };
        let path = match sql::value_to_string(&row[1]) {
            Some(v) => v,
            None => continue,
        };
        let consumer_paths = sql::value_to_string(&row[2]).unwrap_or_default();

        if analyze_noise(&path, &symbol, include_tests) {
            continue;
        }
        let paths: Vec<&str> = consumer_paths
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !paths.is_empty() && paths.iter().all(|p| is_test_path(p)) {
            lines.push(format!(
                "{}  test_consumers={}  ({})",
                short_name(&symbol),
                paths.len(),
                path
            ));
        }
    }
    lines.truncate(limit);
    lines
}

pub fn dead_files(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "d").unwrap();
    let sql_str = format!(
        r#"
        SELECT d.relative_path
        FROM documents d
        WHERE NOT EXISTS (
            SELECT 1
            FROM defn_enclosing_ranges der
            JOIN mentions m ON m.symbol_id = der.symbol_id AND m.role != 1
            JOIN chunks c ON m.chunk_id = c.id
            WHERE der.document_id = d.id AND c.document_id != d.id
        ){}
        ORDER BY d.relative_path
        LIMIT ?
        "#,
        scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    let mut lines = Vec::new();
    for row in rows {
        let path = match row.first().and_then(sql::value_to_string) {
            Some(v) => v,
            None => continue,
        };
        if !include_tests && is_test_path(&path) {
            continue;
        }
        if is_generated_analyze_path(&path) {
            continue;
        }
        lines.push(path);
        if lines.len() >= limit {
            break;
        }
    }
    if lines.is_empty() {
        vec!["(none)".to_string()]
    } else {
        lines
    }
}

pub fn dead_exports(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) = path_filter_sql(conn, scope, "def_d").unwrap();
    let sql_str = format!(
        r#"
        SELECT gs.id, gs.symbol, def_d.relative_path,
               sym_def.end_line - sym_def.start_line + 1 AS loc,
               def_d.id
        FROM global_symbols gs
        {}
        WHERE NOT EXISTS (
            SELECT 1
            FROM mentions m
            JOIN chunks c ON m.chunk_id = c.id
            WHERE m.symbol_id = gs.id
              AND m.role != 1
              AND c.document_id != def_d.id
        ){}
        ORDER BY loc DESC, def_d.relative_path
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();
    format_dead_export_rows(conn, rows, &LiveIndex::new(conn), include_tests, limit)
}

pub fn top_coupling(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
) -> Vec<String> {
    let (scope_clause, scope_params) =
        path_filter_sql_any(conn, scope, &["def_d", "ref_d"]).unwrap();
    let sql_str = format!(
        r#"
        SELECT def_d.relative_path AS file1,
               ref_d.relative_path AS file2,
               COUNT(DISTINCT gs.id) AS shared
        FROM mentions m
        JOIN chunks c ON m.chunk_id = c.id
        JOIN documents ref_d ON c.document_id = ref_d.id
        JOIN global_symbols gs ON m.symbol_id = gs.id
        {}
        WHERE m.role != 1 AND def_d.id != ref_d.id{}
        GROUP BY def_d.id, ref_d.id
        ORDER BY shared DESC
        LIMIT ?
        "#,
        SYM_DEF_JOIN, scope_clause
    );
    let limit_val = (limit * 5) as i64;
    let mut params: Vec<&dyn rusqlite::types::ToSql> = scope_params
        .iter()
        .map(|s| s as &dyn rusqlite::types::ToSql)
        .collect();
    params.push(&limit_val as &dyn rusqlite::types::ToSql);
    let rows = sql::query_all(conn, &sql_str, &params).unwrap_or_default();

    rows.into_iter()
        .filter_map(|row| {
            if row.len() < 3 {
                return None;
            }
            let file1 = sql::value_to_string(&row[0])?;
            let file2 = sql::value_to_string(&row[1])?;
            let shared = sql::value_to_i64(&row[2])?;
            if file_pair_noise(&file1, &file2, include_tests) {
                return None;
            }
            Some(format!("{}  <->  {}  shared={}", file1, file2, shared))
        })
        .take(limit)
        .collect()
}

fn scope_suffix(scope: Option<&str>) -> String {
    scope.map(|s| format!(" [{}]", s)).unwrap_or_default()
}

pub fn run_all(
    conn: &rusqlite::Connection,
    limit: usize,
    include_tests: bool,
    scope: Option<&str>,
    priorities: Option<&std::collections::HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
    check_keys: Option<&std::collections::HashSet<String>>,
) -> Vec<Section> {
    let suffix = scope_suffix(scope);
    let include = include_tests;
    let scope_val = scope;
    let checks = vec![
        Check {
            key: "cycles".to_string(),
            priority: Priority::High,
            title: format!("Cycles (file dependencies){}", suffix),
            run: Box::new(move |c, l| cycles(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "unreferenced".to_string(),
            priority: Priority::High,
            title: format!("Unreferenced symbols (no refs){}", suffix),
            run: Box::new(move |c, l| unreferenced_symbols(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "dead_exports".to_string(),
            priority: Priority::High,
            title: format!("Dead exports (no in-file or external use){}", suffix),
            run: Box::new(move |c, l| dead_exports(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "dead_files".to_string(),
            priority: Priority::High,
            title: format!("Dead files (no importers){}", suffix),
            run: Box::new(move |c, l| dead_files(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "stale_types".to_string(),
            priority: Priority::High,
            title: format!("Stale types (no external consumers){}", suffix),
            run: Box::new(move |c, l| stale_types(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "same_file_only".to_string(),
            priority: Priority::Medium,
            title: format!("Same-file only (in-file use, not exported){}", suffix),
            run: Box::new(move |c, l| same_file_only(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "test_only".to_string(),
            priority: Priority::Low,
            title: format!(
                "Test-only consumers (index may miss same-file calls){}",
                suffix
            ),
            run: Box::new(move |c, l| symbols_test_only_consumers(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "top_coupling".to_string(),
            priority: Priority::Low,
            title: format!("Top coupling (file pairs){}", suffix),
            run: Box::new(move |c, l| top_coupling(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "bottlenecks".to_string(),
            priority: Priority::Low,
            title: format!("Bottlenecks (fan-in x fan-out){}", suffix),
            run: Box::new(move |c, l| bottlenecks(c, l, include, scope_val)),
            false_positive_preface: None,
        },
        Check {
            key: "hotspots".to_string(),
            priority: Priority::Low,
            title: format!("Hotspots (most referenced){}", suffix),
            run: Box::new(move |c, l| hotspots(c, l, include, scope_val)),
            false_positive_preface: None,
        },
    ];
    let mut local_budget = RowBudget::new(limit);
    let budget_ref = match budget {
        Some(b) => b,
        None => &mut local_budget,
    };
    run_checks(
        checks,
        conn,
        limit,
        priorities,
        Some(budget_ref),
        check_keys,
    )
}
