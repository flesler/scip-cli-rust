// Priority ordering and filtering for analyze dashboards

use std::collections::HashSet;
use std::str::FromStr;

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
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "high" | "h" | "1" => Ok(Priority::High),
            "medium" | "m" | "2" => Ok(Priority::Medium),
            "low" | "l" | "3" => Ok(Priority::Low),
            _ => Err(()),
        }
    }
}

const ORDER: &[Priority] = &[Priority::High, Priority::Medium, Priority::Low];

#[allow(dead_code)]
pub fn parse_priorities(value: Option<&str>) -> Option<HashSet<Priority>> {
    let value = value?;
    let mut out = HashSet::new();
    for part in value.replace(' ', "").split(',') {
        if part.is_empty() {
            continue;
        }
        if let Ok(p) = Priority::from_str(part) {
            out.insert(p);
        } else {
            let allowed = ORDER
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!(
                "unknown analyze priority {:?} (use {} or 1/2/3)",
                part, allowed
            );
            return None;
        }
    }
    Some(out)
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
    ("dead_exports", "SCIP may miss dynamic loading (loadFiles, GraphQL) and default-export object members — verify with rdeps/rg before deleting."),
    ("unreferenced", "No mentions in the index — symbols may still run via dynamic import or side-effect registration."),
    ("same_file_only", "Referenced only in the defining file — often handlers or private helpers, not dead exports."),
    ("stale_types", "No cross-file refs in the index — may still be used in-file or as a type-only shape."),
    ("cycles", "Remaining cycles may be barrel re-exports; confirm before refactoring."),
    ("dead_in_file", "SCIP may miss dynamic loading and default-export indirection — verify with rdeps/rg before deleting."),
    ("unreferenced_in_file", "No mentions in the index — may still be used in-file via handlers or dynamic registration."),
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

    pub fn consume(&mut self, count: usize) {
        self.remaining = self.remaining.saturating_sub(count);
    }
}

pub fn run_checks<'a>(
    checks: Vec<Check<'a>>,
    conn: &rusqlite::Connection,
    limit: usize,
    priorities: Option<&HashSet<Priority>>,
    budget: Option<&mut RowBudget>,
) -> Vec<crate::analyze::common::Section> {
    let mut selected: Vec<&Check> = checks
        .iter()
        .filter(|c| priorities.map(|p| p.contains(&c.priority)).unwrap_or(true))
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
