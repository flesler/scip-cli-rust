// Priority ordering and filtering for analyze dashboards

use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    High,
    Medium,
    Low,
}

impl Priority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Priority::High => "high",
            Priority::Medium => "medium",
            Priority::Low => "low",
        }
    }
}

impl std::str::FromStr for Priority {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "high" | "h" | "1" => Ok(Priority::High),
            "medium" | "m" | "2" => Ok(Priority::Medium),
            "low" | "l" | "3" => Ok(Priority::Low),
            _ => Err(format!(
                "unknown analyze priority {:?} (use high, medium, low or 1/2/3)",
                s
            )),
        }
    }
}

const ORDER: &[Priority] = &[Priority::High, Priority::Medium, Priority::Low];

pub const CHECK_KEYS: &[&str] = &[
    "affected",
    "bottlenecks",
    "change_surface",
    "consumer_files",
    "coupling",
    "cycles",
    "dead_exports",
    "dead_files",
    "dead_in_file",
    "def_context",
    "dependencies",
    "file_consumers",
    "hotspots",
    "imports_summary",
    "same_file_only",
    "stale_types",
    "symbol_pressure",
    "test_only",
    "top_coupling",
    "top_symbols",
    "unreferenced",
    "unused_imports",
];

pub fn parse_priorities(value: Option<&str>) -> Result<Option<HashSet<Priority>>, String> {
    if value.is_none() || value.is_some_and(|v| v.trim().is_empty()) {
        return Ok(None);
    }
    let mut out = HashSet::new();
    for part in value.unwrap().replace(' ', "").split(',') {
        if part.is_empty() {
            continue;
        }
        out.insert(part.parse()?);
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

pub fn parse_checks(values: Option<&[String]>) -> Result<Option<HashSet<String>>, String> {
    if values.is_none() || values.unwrap().is_empty() {
        return Ok(None);
    }
    let mut out = HashSet::new();
    for value in values.unwrap() {
        for part in value.replace(' ', "").split(',') {
            if part.is_empty() {
                continue;
            }
            let key = part.to_lowercase();
            if !CHECK_KEYS.contains(&key.as_str()) {
                let allowed = CHECK_KEYS.join(", ");
                return Err(format!(
                    "unknown analyze check {:?} (use {})",
                    part, allowed
                ));
            }
            out.insert(key);
        }
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

type CheckFn<'a> = Box<dyn Fn(&rusqlite::Connection, usize) -> Vec<String> + 'a>;

pub struct Check<'a> {
    pub key: String,
    pub priority: Priority,
    pub title: String,
    pub run: CheckFn<'a>,
    pub false_positive_preface: Option<String>,
}

impl Check<'_> {
    pub fn labeled_title(&self) -> String {
        format!("[{}] {}", self.priority.as_str(), self.title)
    }
}

pub const FALSE_POSITIVE_PREFACES: &[(&str, &str)] = &[
    (
        "dead_exports",
        "SCIP may miss dynamic loading (loadFiles, GraphQL), default-export object members, and some export const arrows — verify with rdeps/rg before deleting.",
    ),
    (
        "dead_files",
        "Empty rdeps in the index. SCIP often records export const / arrow files as module-only, so named imports (routes, barrels) may not count; same for dynamic require. Confirm with rg.",
    ),
    (
        "unreferenced",
        "No mentions in the index — may still run via dynamic import, side-effect registration, or a call SCIP did not record.",
    ),
    (
        "same_file_only",
        "Referenced only in the defining file — often handlers or private helpers, or an external call SCIP missed; not necessarily a dead export.",
    ),
    (
        "stale_types",
        "No cross-file refs in the index — may still be used in-file, as a type-only import SCIP dropped, or as a structural shape.",
    ),
    ("cycles", "Remaining cycles may be barrel re-exports; confirm before refactoring."),
    (
        "dead_in_file",
        "SCIP may miss dynamic loading, default-export indirection, and some export const arrows — verify with rdeps/rg before deleting.",
    ),
    (
        "unreferenced_in_file",
        "No mentions in the index — may still be used in-file via handlers or dynamic registration.",
    ),
    (
        "unused_imports",
        "Import may still be a type-only use or a name SCIP did not bind — confirm before removing.",
    ),
    (
        "test_only",
        "Index may miss same-file production calls, so this can look test-only when it is not.",
    ),
];

pub fn preface_for(key: &str) -> Option<&'static str> {
    FALSE_POSITIVE_PREFACES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
}

pub struct RowBudget {
    pub remaining: usize,
}

impl RowBudget {
    pub fn new(limit: usize) -> Self {
        RowBudget { remaining: limit }
    }

    pub fn exhausted(&self) -> bool {
        self.remaining == 0
    }
}

pub fn run_checks<'a>(
    checks: Vec<Check<'a>>,
    conn: &rusqlite::Connection,
    limit: usize,
    priorities: Option<&HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
    check_keys: Option<&HashSet<String>>,
) -> Vec<crate::analyze::common::Section> {
    let mut selected: Vec<&Check> = checks
        .iter()
        .filter(|c| priorities.map(|p| p.contains(&c.priority)).unwrap_or(true))
        .filter(|c| check_keys.map(|k| k.contains(&c.key)).unwrap_or(true))
        .collect();
    selected.sort_by(|a, b| {
        let a_order = ORDER.iter().position(|&p| p == a.priority).unwrap_or(99);
        let b_order = ORDER.iter().position(|&p| p == b.priority).unwrap_or(99);
        a_order.cmp(&b_order).then_with(|| a.key.cmp(&b.key))
    });

    let mut budget_owned = budget.as_ref().map(|b| b.remaining).unwrap_or(limit);
    let mut sections = Vec::new();

    for check in selected {
        if budget_owned == 0 {
            break;
        }
        let mut lines = (check.run)(conn, budget_owned);
        if lines != vec!["(none)"] {
            lines.truncate(budget_owned);
            budget_owned = budget_owned.saturating_sub(lines.len());
        }
        let preface = check
            .false_positive_preface
            .as_deref()
            .or_else(|| preface_for(&check.key));
        sections.push(crate::analyze::common::section(
            &check.labeled_title(),
            lines,
            preface,
        ));
    }

    if let Some(b) = budget {
        b.remaining = budget_owned;
    }

    sections
}
