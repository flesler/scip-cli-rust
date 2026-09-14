// Priority ordering and filtering for analyze dashboards

use std::collections::HashSet;

use crate::analyze::live::{bind_live, reset_live};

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
        "Warn: SCIP misses require()/default exports; empty rdeps is not unused. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "dead_files",
        "Warn: SCIP often has no import edge (named import, barrel, require). Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "unreferenced",
        "Warn: no index mentions — may still be called dynamically. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "same_file_only",
        "Warn: in-file only in SCIP — callers may be unindexed. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "stale_types",
        "Warn: type-only imports are often dropped by SCIP. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "cycles",
        "Warn: remaining cycles may be barrel re-exports. Confirm the listed files before refactoring.",
    ),
    (
        "dead_in_file",
        "Warn: SCIP may miss dynamic loading and export const arrows. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "unreferenced_in_file",
        "Warn: no index mentions — may still be registered dynamically. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "unused_imports",
        "Warn: may still be a type-only use SCIP did not bind. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
    (
        "test_only",
        "Warn: index may miss production calls, so this can look test-only. Verify each row: rg -F STEM  (STEM = basename of the (...) path, no extension; ignore hits in that same file)",
    ),
];

pub const TRUNCATION_LINE: &str = "… truncated (raise --limit or --per-check-limit)";

const REDUNDANT_IF_COVERED: &[(&str, &[&str])] =
    &[("unreferenced", &["dead_exports", "dead_in_file"])];

pub fn preface_for(key: &str) -> Option<String> {
    FALSE_POSITIVE_PREFACES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, body)| body.to_string())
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

pub fn check_row_cap(remaining: usize, per_check_limit: Option<usize>) -> usize {
    match per_check_limit {
        Some(cap) => remaining.min(cap),
        None => remaining,
    }
}

pub fn run_checks<'a>(
    checks: Vec<Check<'a>>,
    conn: &rusqlite::Connection,
    limit: usize,
    priorities: Option<&HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
    check_keys: Option<&HashSet<String>>,
    per_check_limit: Option<usize>,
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

    let keys: HashSet<&str> = selected.iter().map(|c| c.key.as_str()).collect();
    let skip: HashSet<&str> = REDUNDANT_IF_COVERED
        .iter()
        .filter_map(|(redundant, covers)| {
            if keys.contains(redundant) && covers.iter().any(|cover| keys.contains(cover)) {
                Some(*redundant)
            } else {
                None
            }
        })
        .collect();
    if !skip.is_empty() {
        selected.retain(|check| !skip.contains(check.key.as_str()));
    }

    let mut budget_owned = budget.as_ref().map(|b| b.remaining).unwrap_or(limit);
    let mut sections = Vec::new();
    let mut remaining_after = selected.clone();
    let mut broke_early = false;
    let live_guard = bind_live(conn);

    for (index, check) in selected.iter().enumerate() {
        if budget_owned == 0 {
            remaining_after = selected[index..].to_vec();
            broke_early = true;
            break;
        }
        let cap = check_row_cap(budget_owned, per_check_limit);
        let raw = (check.run)(conn, cap + 1);
        let lines = if raw.is_empty() || raw == vec!["(none)"] {
            raw
        } else {
            let truncated = raw.len() > cap;
            let mut lines = raw;
            lines.truncate(cap);
            budget_owned = budget_owned.saturating_sub(lines.len());
            if truncated {
                lines.push(TRUNCATION_LINE.to_string());
            }
            lines
        };
        let preface = check
            .false_positive_preface
            .clone()
            .or_else(|| preface_for(&check.key));
        sections.push(crate::analyze::common::section(
            &check.labeled_title(),
            lines,
            preface.as_deref(),
        ));
    }

    if !broke_early {
        remaining_after = Vec::new();
    }

    if !remaining_after.is_empty() && budget_owned == 0 {
        sections.push(crate::analyze::common::section(
            "[note] Output truncated",
            vec!["global --limit reached; later checks skipped (raise --limit)".to_string()],
            None,
        ));
    }

    if let Some(b) = budget {
        b.remaining = budget_owned;
    }

    reset_live(live_guard);
    sections
}
