// Analyze module for code quality checks

pub mod common;
pub mod file;
pub mod graph;
pub mod live;
pub mod project;
pub mod sections;
pub mod symbol;
pub mod targets;

use anyhow::Result;
use rusqlite::Connection;

pub use common::Section;
pub use sections::Priority;

pub fn analyze_project(
    db: &Connection,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&[Priority]>,
) -> Result<Vec<Section>> {
    let mut sections = Vec::new();

    // High priority checks
    if priorities
        .map(|p| p.contains(&Priority::High))
        .unwrap_or(true)
    {
        sections.push(Section {
            title: "Dead Exports".to_string(),
            preface: Some("Functions/methods with no references".to_string()),
            lines: project::dead_exports(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Cycles".to_string(),
            preface: Some("Circular dependencies between modules".to_string()),
            lines: project::cycles(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Unreferenced Symbols".to_string(),
            preface: Some("Symbols with no references".to_string()),
            lines: project::unreferenced_symbols(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Stale Types".to_string(),
            preface: Some("Types with no references".to_string()),
            lines: project::stale_types(db, limit, include_tests, path_scope),
        });
    }

    // Medium priority checks
    if priorities
        .map(|p| p.contains(&Priority::Medium))
        .unwrap_or(true)
    {
        sections.push(Section {
            title: "Same File Only".to_string(),
            preface: Some("Symbols only used in their defining file".to_string()),
            lines: project::same_file_only(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Test Only Consumers".to_string(),
            preface: Some("Symbols only consumed by tests".to_string()),
            lines: project::symbols_test_only_consumers(db, limit, include_tests, path_scope),
        });
    }

    // Low priority checks
    if priorities
        .map(|p| p.contains(&Priority::Low))
        .unwrap_or(true)
    {
        sections.push(Section {
            title: "Hotspots".to_string(),
            preface: Some("Files with high change frequency".to_string()),
            lines: project::hotspots(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Bottlenecks".to_string(),
            preface: Some("Functions with high fan-in".to_string()),
            lines: project::bottlenecks(db, limit, include_tests, path_scope),
        });

        sections.push(Section {
            title: "Top Coupling".to_string(),
            preface: Some("Files with high coupling".to_string()),
            lines: project::top_coupling(db, limit, include_tests, path_scope),
        });
    }

    Ok(sections)
}

pub fn analyze_target(
    db: &Connection,
    target: &str,
    path_scope: Option<&str>,
    limit: usize,
    _include_tests: bool,
    _priorities: Option<&[Priority]>,
) -> Result<Vec<Section>> {
    let mut sections = Vec::new();

    // Check if target is a file
    if target.ends_with(".ts")
        || target.ends_with(".tsx")
        || target.ends_with(".js")
        || target.ends_with(".jsx")
    {
        let file_sections = file::run_all(db, target, limit, None);
        sections.extend(file_sections);
    } else {
        // Assume it's a symbol - need to resolve it first
        let symbols = crate::queries::resolve_symbol(db, target, None, Some(1), path_scope)?;
        if let Some((symbol_id, _, _)) = symbols.first() {
            let symbol_sections = symbol::run_all(db, *symbol_id, limit, None);
            sections.extend(symbol_sections);
        }
    }

    Ok(sections)
}
