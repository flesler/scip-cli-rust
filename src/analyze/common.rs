// Shared SQL helpers and formatting for analyze checks

use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

use crate::symbols::{extract_leaf_name, is_module_symbol};

pub const SYM_DEF_JOIN: &str = r#"
    JOIN defn_enclosing_ranges sym_def ON sym_def.symbol_id = gs.id
    JOIN documents def_d ON sym_def.document_id = def_d.id
"#;

/// Cap rows scanned when post-filtering SQL (filters drop many SCIP false hits).
pub const ANALYZE_MAX_SCAN_ROWS: usize = 10_000;

/// Fetch SQL pages until `limit` rows pass `accept`, or data is exhausted.
///
/// Use only when a check post-filters SQL rows (analyze_noise, live heuristics, …).
/// Checks that format every SQL row as-is should use a single `LIMIT ?` instead.
pub fn collect_until_limit<Row>(
    limit: usize,
    fetch_page: impl FnMut(usize, usize) -> Vec<Row>,
    accept: impl FnMut(&Row) -> Option<String>,
) -> Vec<String> {
    collect_until_limit_opts(limit, fetch_page, accept, None, ANALYZE_MAX_SCAN_ROWS)
}

pub fn collect_until_limit_opts<Row>(
    limit: usize,
    mut fetch_page: impl FnMut(usize, usize) -> Vec<Row>,
    mut accept: impl FnMut(&Row) -> Option<String>,
    page_size: Option<usize>,
    max_scan: usize,
) -> Vec<String> {
    let batch = page_size.unwrap_or_else(|| limit.max(50));
    let mut lines = Vec::new();
    let mut offset = 0usize;
    let mut scanned = 0usize;
    while lines.len() < limit {
        let rows = fetch_page(batch, offset);
        if rows.is_empty() {
            break;
        }
        for row in &rows {
            scanned += 1;
            if scanned > max_scan {
                return lines;
            }
            if let Some(line) = accept(row) {
                lines.push(line);
                if lines.len() >= limit {
                    return lines;
                }
            }
        }
        if rows.len() < batch {
            break;
        }
        offset += rows.len();
    }
    lines
}

/// Fill `limit` rows from a capped producer that can return more candidates on retry.
///
/// Used when results are not SQL-paginated (e.g. graph cycle search). `produce(cap)`
/// must return a deterministic prefix as `cap` grows; already-seen strings are skipped.
pub fn collect_from_producer(
    limit: usize,
    produce: impl FnMut(usize) -> Vec<String>,
    accept: impl FnMut(&str) -> Option<String>,
) -> Vec<String> {
    collect_from_producer_opts(limit, produce, accept, ANALYZE_MAX_SCAN_ROWS)
}

pub fn collect_from_producer_opts(
    limit: usize,
    mut produce: impl FnMut(usize) -> Vec<String>,
    accept: impl FnMut(&str) -> Option<String>,
    max_scan: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    let mut scanned = 0usize;
    let mut fetch_cap = limit;
    let mut accept = accept;
    while lines.len() < limit && fetch_cap <= max_scan {
        let candidates = produce(fetch_cap);
        if candidates.is_empty() {
            break;
        }
        let candidate_count = candidates.len();
        for candidate in candidates {
            if !seen.insert(candidate.clone()) {
                continue;
            }
            scanned += 1;
            if scanned > max_scan {
                return lines;
            }
            if let Some(line) = accept(&candidate) {
                lines.push(line);
                if lines.len() >= limit {
                    return lines;
                }
            }
        }
        if candidate_count < fetch_cap {
            break;
        }
        fetch_cap += limit;
    }
    lines
}

/// Filter an in-memory candidate list until `limit` rows pass `accept`.
pub fn collect_from_iterable(
    limit: usize,
    candidates: impl IntoIterator<Item = String>,
    accept: impl FnMut(&str) -> Option<String>,
) -> Vec<String> {
    collect_from_iterable_opts(limit, candidates, accept, ANALYZE_MAX_SCAN_ROWS)
}

pub fn collect_from_iterable_opts(
    limit: usize,
    candidates: impl IntoIterator<Item = String>,
    accept: impl FnMut(&str) -> Option<String>,
    max_scan: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut scanned = 0usize;
    let mut accept = accept;
    for candidate in candidates {
        scanned += 1;
        if scanned > max_scan {
            break;
        }
        if let Some(line) = accept(&candidate) {
            lines.push(line);
            if lines.len() >= limit {
                break;
            }
        }
    }
    lines
}

pub fn short_name(symbol: &str) -> String {
    if is_module_symbol(symbol) {
        return "(module)".to_string();
    }
    let leaf = extract_leaf_name(symbol);
    if !leaf.is_empty() {
        return leaf;
    }
    if symbol.ends_with('/') {
        return "(module)".to_string();
    }
    let last = symbol.rsplit('/').next().unwrap_or(symbol);
    last.chars().take(60).collect()
}

pub fn is_test_path(relative_path: &str) -> bool {
    let p = relative_path.replace('\\', "/");
    let lower = p.to_lowercase();
    if lower.starts_with("tests/") || lower.starts_with("test/") {
        return true;
    }
    if lower.contains("/tests/") || lower.contains("/test/") || lower.contains("/__tests__/") {
        return true;
    }
    if lower.contains("/__fixtures__/") || lower.contains("/__mocks__/") {
        return true;
    }
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.contains(".test.") || name.contains(".spec.") || name.contains(".mocha.") {
        return true;
    }
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    if stem.ends_with("_test") || stem.ends_with("_spec") {
        return true;
    }
    if name.contains("test-fixture") || name.contains("test_fixture") || name.contains("test-mocks")
    {
        return true;
    }
    if name.starts_with("test_") && name.ends_with(".py") {
        return true;
    }
    name == "conftest.py"
}

pub fn is_dynamic_loader_path(relative_path: &str) -> bool {
    let p = relative_path.replace('\\', "/").to_lowercase();
    p.contains("/migrations/")
}

/// True for main() in __main__.py — argparse entrypoints SCIP does not link to callers.
pub fn is_python_main_entrypoint(relative_path: &str, symbol: &str) -> bool {
    if short_name(symbol) != "main" {
        return false;
    }
    relative_path.replace('\\', "/").ends_with("__main__.py")
}

pub fn analyze_noise(relative_path: &str, symbol: &str, include_tests: bool) -> bool {
    if !include_tests && is_test_path(relative_path) {
        return true;
    }
    if short_name(symbol).starts_with('_') {
        return true;
    }
    if is_python_main_entrypoint(relative_path, symbol) {
        return true;
    }
    if is_dynamic_loader_path(relative_path) {
        return true;
    }
    let name = short_name(symbol);
    if name == "<constructor>" || name == "constructor" {
        return true;
    }
    is_analyze_dashboard_export(relative_path, symbol)
}

static ANALYZE_DASHBOARD_SUFFIXES: &[&str] =
    &["analyze/project.py", "analyze/file.py", "analyze/symbol.py"];

pub fn is_analyze_dashboard_export(relative_path: &str, symbol: &str) -> bool {
    let path = relative_path.replace('\\', "/");
    if !ANALYZE_DASHBOARD_SUFFIXES
        .iter()
        .any(|suffix| path.ends_with(suffix))
    {
        return false;
    }
    let name = short_name(symbol);
    symbol.contains("().") || name.ends_with(')')
}

pub fn is_component_props_type(symbol: &str) -> bool {
    let name = short_name(symbol);
    !name.is_empty()
        && name.ends_with("Props")
        && symbol.rsplit('/').next().unwrap_or(symbol).contains('#')
}

pub fn stale_type_noise(relative_path: &str, symbol: &str, consumers: i64) -> bool {
    if is_component_props_type(symbol) {
        return true;
    }
    if consumers > 0 {
        return false;
    }
    let name = short_name(symbol);
    if name.is_empty() || name == "(module)" {
        return false;
    }
    if !name.chars().next().unwrap().is_uppercase() {
        return false;
    }
    let path = relative_path.replace('\\', "/");
    path.ends_with("config.py")
        || path.ends_with("scope.py")
        || path.ends_with("analyze/targets.py")
}

pub fn file_pair_noise(file1: &str, file2: &str, include_tests: bool) -> bool {
    if include_tests {
        return false;
    }
    is_test_path(file1) || is_test_path(file2)
}

pub fn cycle_path_noise(cycle_line: &str, include_tests: bool) -> bool {
    if include_tests {
        return false;
    }
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s<->\s|\s->\s").unwrap());
    let mut parts = RE.split(cycle_line);
    parts.any(|part| {
        let part = part.trim();
        !part.is_empty() && is_test_path(part)
    })
}

pub struct Section {
    pub title: String,
    pub lines: Vec<String>,
    pub preface: Option<String>,
}

pub fn section(title: &str, lines: Vec<String>, preface: Option<&str>) -> Section {
    if lines.is_empty() || lines == vec!["(none)"] {
        Section {
            title: title.to_string(),
            lines: vec!["(none)".to_string()],
            preface: None,
        }
    } else {
        Section {
            title: title.to_string(),
            lines,
            preface: preface.map(|s| s.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::collect_from_iterable;

    #[test]
    fn collect_from_iterable_respects_limit_and_filter() {
        let candidates = vec!["keep".to_string(), "drop".to_string()];
        let lines = collect_from_iterable(1, candidates, |candidate| {
            if candidate == "drop" {
                None
            } else {
                Some(candidate.to_string())
            }
        });
        assert_eq!(lines, vec!["keep"]);
    }
}
