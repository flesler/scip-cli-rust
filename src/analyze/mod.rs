// Analyze module for code quality checks

pub mod common;
pub mod file;
pub mod graph;
pub mod live;
pub mod project;
pub mod sections;
pub mod symbol;
pub mod targets;

use std::collections::HashSet;

use anyhow::Result;
use rusqlite::Connection;

pub use common::Section;
pub use sections::{parse_checks, parse_priorities, Priority, RowBudget};

/// File-target analyze always includes that file, even when it is a test path.
pub fn project_include_tests(include_tests: bool, scope: Option<&str>) -> bool {
    if let Some(scope) = scope {
        if common::is_test_path(scope) {
            return true;
        }
    }
    include_tests
}

pub fn analyze_project(
    db: &Connection,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&HashSet<Priority>>,
    check_keys: Option<&HashSet<String>>,
    per_check_limit: Option<usize>,
) -> Result<Vec<Section>> {
    let mut budget = RowBudget::new(limit);
    Ok(project::run_all(
        db,
        limit,
        include_tests,
        path_scope,
        priorities,
        Some(&mut budget),
        check_keys,
        per_check_limit,
    ))
}

pub fn analyze_target(
    db: &Connection,
    target: &str,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&HashSet<Priority>>,
    check_keys: Option<&HashSet<String>>,
    per_check_limit: Option<usize>,
) -> Result<Vec<Section>> {
    use targets::AnalyzeKind;

    let project_root = std::env::current_dir()?;
    let resolved = targets::resolve_analyze_target(db, target, &project_root, path_scope)?;

    let mut sections = Vec::new();
    let mut budget = RowBudget::new(limit);

    match resolved.kind {
        AnalyzeKind::Dir => {
            let scope = resolved.scope.as_deref().unwrap_or("");
            sections.extend(project::run_all(
                db,
                limit,
                include_tests,
                Some(scope),
                priorities,
                Some(&mut budget),
                check_keys,
                per_check_limit,
            ));

            let files = targets::list_dir_files(db, scope, include_tests);
            let total = files.len();
            let files_to_show = if total > targets::MAX_DIR_FILES {
                &files[..targets::MAX_DIR_FILES]
            } else {
                &files
            };

            if !files.is_empty() {
                sections.push(common::section(
                    &format!("Files in {}", scope),
                    vec![format!(
                        "{} shown of {} indexed",
                        files_to_show.len(),
                        total
                    )],
                    None,
                ));
            }

            for path in files_to_show {
                if budget.exhausted() {
                    break;
                }
                sections.extend(file::run_all(
                    db,
                    path,
                    limit,
                    priorities,
                    Some(&mut budget),
                    check_keys,
                    per_check_limit,
                ));
            }
        }
        AnalyzeKind::File => {
            let scope = resolved.scope.as_deref().unwrap_or("");
            let file_include = project_include_tests(include_tests, Some(scope));
            sections.extend(project::run_all(
                db,
                limit,
                file_include,
                Some(scope),
                priorities,
                Some(&mut budget),
                check_keys,
                per_check_limit,
            ));

            if !budget.exhausted() {
                sections.extend(file::run_all(
                    db,
                    scope,
                    limit,
                    priorities,
                    Some(&mut budget),
                    check_keys,
                    per_check_limit,
                ));
            }
        }
        AnalyzeKind::Symbol => {
            let symbol_name = resolved.symbol_name.as_deref().unwrap_or(target);
            let symbols =
                crate::queries::resolve_symbol(db, symbol_name, None, Some(1), path_scope)?;
            if let Some((symbol_id, _, _)) = symbols.first() {
                sections.extend(symbol::run_all(
                    db,
                    *symbol_id,
                    limit,
                    priorities,
                    Some(&mut budget),
                    check_keys,
                    per_check_limit,
                ));
            }
        }
    }

    Ok(sections)
}
