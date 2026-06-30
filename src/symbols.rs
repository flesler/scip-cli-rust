// SCIP symbol parsing and kind inference

use regex::Regex;
use std::sync::LazyLock;

use crate::sql;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Property,
    Unknown,
}

impl std::fmt::Display for SymbolKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl SymbolKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SymbolKind::Function => "function",
            SymbolKind::Method => "method",
            SymbolKind::Class => "class",
            SymbolKind::Property => "property",
            SymbolKind::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "function" => Some(SymbolKind::Function),
            "method" => Some(SymbolKind::Method),
            "class" => Some(SymbolKind::Class),
            "property" => Some(SymbolKind::Property),
            "unknown" => Some(SymbolKind::Unknown),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn filterable_values() -> Vec<&'static str> {
        vec!["function", "method", "class", "property"]
    }
}

pub fn kind_sql_clause(kind: &str) -> &'static str {
    match kind {
        "function" => " AND gs.symbol LIKE '%().' AND gs.symbol NOT LIKE '%#%().'",
        "method" => " AND gs.symbol LIKE '%#%' AND gs.symbol LIKE '%().'",
        "class" => " AND gs.symbol LIKE '%#' AND gs.symbol NOT LIKE '%().'",
        "property" => " AND gs.symbol LIKE '%#typeLiteral%'",
        _ => "",
    }
}

#[allow(dead_code)]
pub fn is_variable_symbol(s: &str) -> bool {
    if s.ends_with('/') || s.contains(").(") || s.contains("#typeLiteral") {
        return false;
    }
    s.ends_with('.') && !s.ends_with("().")
}

pub fn sql_exclude_variable_symbols(column: &str) -> String {
    let c = column;
    format!(
        "NOT ({} LIKE '%.' AND {} NOT LIKE '%().' \
         AND {} NOT LIKE '%#typeLiteral%' AND {} NOT LIKE '%).(%' \
         AND {} NOT LIKE '%/')",
        c, c, c, c, c
    )
}

pub fn is_module_symbol(s: &str) -> bool {
    s.ends_with('/')
}

#[allow(dead_code)]
pub fn is_type_or_interface_symbol(s: &str) -> bool {
    if s.ends_with('/') || s.ends_with("().") {
        return false;
    }
    if s.contains("#typeLiteral") {
        return true;
    }
    let tail = s.rsplit('/').next().unwrap_or(s);
    tail.contains('#')
}

#[allow(dead_code)]
pub fn cycle_edge_type_sql(column: &str) -> String {
    let c = column;
    format!(
        "({} LIKE '%().' OR {} LIKE '%/' OR ({} NOT LIKE '%#%' AND {} NOT LIKE '%#typeLiteral%'))",
        c, c, c, c
    )
}

pub fn cycle_runtime_edge_sql(column: &str) -> String {
    let c = column;
    format!(
        "({} LIKE '%().' OR ({} NOT LIKE '%#%' AND {} NOT LIKE '%#typeLiteral%' AND {} NOT LIKE '%/'))",
        c, c, c, c
    )
}

pub fn infer_kind(symbol: &str) -> SymbolKind {
    if symbol.contains('#') && symbol.ends_with("().") {
        return SymbolKind::Method;
    }
    if symbol.ends_with("().") {
        return SymbolKind::Function;
    }
    if symbol.ends_with('#') {
        let name = symbol
            .rsplit('/')
            .next()
            .unwrap_or(symbol)
            .trim_end_matches('#');
        if let Some(first) = name.chars().next() {
            if first.is_uppercase() {
                return SymbolKind::Class;
            }
        }
    }
    if symbol.contains("#typeLiteral") && symbol.contains(':') && symbol.ends_with('.') {
        return SymbolKind::Property;
    }
    SymbolKind::Unknown
}

pub fn symbol_like_patterns(leaf: &str) -> Vec<String> {
    let escaped = sql::escape_like(leaf);
    vec![
        format!("%/{}().", escaped),
        format!("%/{}#", escaped),
        format!("%/{}.", escaped),
        format!("%#{}().", escaped),
        format!("%#{}.", escaped),
        format!("%typeLiteral%:{}.", escaped),
    ]
}

pub fn parse_qualified_name(name: &str) -> (Vec<String>, String) {
    if !name.contains('.') {
        return (vec![], name.to_string());
    }
    let parts: Vec<&str> = name.split('.').collect();
    let leaf = parts.last().unwrap().to_string();
    let qualifiers = parts[..parts.len() - 1]
        .iter()
        .map(|s| s.to_string())
        .collect();
    (qualifiers, leaf)
}

pub fn is_parameter_symbol(s: &str) -> bool {
    s.contains(").(")
}

pub fn symbol_matches_qualifier(symbol_str: &str, qualifier_parts: &[String], leaf: &str) -> bool {
    if qualifier_parts.is_empty() {
        return true;
    }

    let tail = symbol_str.rsplit('/').next().unwrap_or(symbol_str);
    let joined = qualifier_parts.join("#");
    if tail.contains(&format!("{}#{}", joined, leaf)) {
        return true;
    }

    let container = qualifier_parts.last().unwrap();
    let pattern = format!(
        r"{}#typeLiteral\d+:{}\.",
        regex::escape(container),
        regex::escape(leaf)
    );
    if let Ok(re) = Regex::new(&pattern) {
        if re.is_match(tail) {
            if qualifier_parts.len() == 1 {
                return true;
            }
            return qualifier_parts[..qualifier_parts.len() - 1]
                .iter()
                .all(|part| symbol_str.contains(part.as_str()));
        }
    }

    let pattern2 = format!("{}#{}", container, leaf);
    if tail.contains(&pattern2) {
        if qualifier_parts.len() == 1 {
            return true;
        }
        return qualifier_parts[..qualifier_parts.len() - 1]
            .iter()
            .all(|part| symbol_str.contains(part.as_str()));
    }

    let dotted = qualifier_parts.join(".");
    if symbol_str.contains(&format!("{}.{}", dotted, leaf))
        || symbol_str.contains(&format!("{}/{}", dotted, leaf))
    {
        return true;
    }

    if symbol_str.contains(".py/") && symbol_str.contains(&format!("{}#{}", container, leaf)) {
        if qualifier_parts.len() == 1 {
            return true;
        }
        return qualifier_parts[..qualifier_parts.len() - 1]
            .iter()
            .all(|part| symbol_str.contains(part.as_str()));
    }

    false
}

pub fn extract_leaf_name(symbol_str: &str) -> String {
    let mut leaf = symbol_str
        .rsplit('/')
        .next()
        .unwrap_or(symbol_str)
        .trim_end_matches(['.', '#'])
        .to_string();
    if leaf.ends_with("()") {
        leaf.truncate(leaf.len() - 2);
    }
    if leaf.contains(':') {
        leaf = leaf.rsplit(':').next().unwrap_or(&leaf).to_string();
    }
    if leaf.contains('#') {
        leaf = leaf.rsplit('#').next().unwrap_or(&leaf).to_string();
    }
    leaf = leaf.replace('`', "");
    if leaf.starts_with("<get>") || leaf.starts_with("<set>") {
        leaf = leaf[5..].to_string();
    }
    leaf
}

static BACKTICK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`]+)`").unwrap());
static PY_PATH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\S+\.py)/").unwrap());

pub fn extract_file_path_from_symbol(symbol_str: &str) -> Option<String> {
    if let Some(caps) = BACKTICK_RE.captures(symbol_str) {
        let m = caps.get(1)?;
        let filename = m.as_str().to_string();
        let before = &symbol_str[..caps.get(0)?.start()];
        let parts: Vec<&str> = before.split_whitespace().collect();
        if parts.len() >= 5 {
            return Some(format!("{}{}", parts[4..].join(" "), filename));
        }
        return Some(filename);
    }
    if let Some(caps) = PY_PATH_RE.captures(symbol_str) {
        return Some(caps.get(1)?.as_str().to_string());
    }
    None
}
