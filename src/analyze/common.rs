// Shared SQL helpers and formatting for analyze checks

use regex::Regex;
use std::sync::LazyLock;

use crate::symbols::{extract_leaf_name, is_module_symbol};

#[allow(dead_code)]
pub const DEFAULT_LIMIT: usize = 20;

pub const SYM_DEF_JOIN: &str = r#"
    JOIN defn_enclosing_ranges sym_def ON sym_def.symbol_id = gs.id
    JOIN documents def_d ON sym_def.document_id = def_d.id
"#;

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
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.contains(".test.") || name.contains(".spec.") {
        return true;
    }
    if name.starts_with("test_") && name.ends_with(".py") {
        return true;
    }
    name == "conftest.py"
}

pub fn is_cli_entrypoint(relative_path: &str, symbol: &str) -> bool {
    if short_name(symbol) != "main" {
        return false;
    }
    let path = relative_path.replace('\\', "/");
    path == "scip_cli/__main__.py" || path.contains("/commands/")
}

pub fn is_generated_analyze_path(relative_path: &str) -> bool {
    let p = relative_path.replace('\\', "/");
    if p.contains("/types/prisma/") {
        return true;
    }
    p.ends_with("types/resolvers.ts")
}

pub fn analyze_noise(relative_path: &str, symbol: &str, include_tests: bool) -> bool {
    if !include_tests && is_test_path(relative_path) {
        return true;
    }
    if is_generated_analyze_path(relative_path) {
        return true;
    }
    if short_name(symbol).starts_with('_') {
        return true;
    }
    if is_cli_entrypoint(relative_path, symbol) {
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
