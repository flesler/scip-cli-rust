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
pub use sections::RowBudget;

pub fn analyze_project(
    db: &Connection,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&[Priority]>,
) -> Result<Vec<Section>> {
    let mut budget = RowBudget::new(limit);
    analyze_project_with_budget(
        db,
        path_scope,
        limit,
        include_tests,
        priorities,
        &mut budget,
    )
}

pub fn analyze_project_with_budget(
    db: &Connection,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&[Priority]>,
    budget: &mut RowBudget,
) -> Result<Vec<Section>> {
    let scope_suffix = path_scope.map(|s| format!(" [{}]", s)).unwrap_or_default();

    let mut sections = Vec::new();

    // High priority checks
    if priorities
        .map(|p| p.contains(&Priority::High))
        .unwrap_or(true)
    {
        if !budget.exhausted() {
            let lines = project::cycles(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[high] Cycles (file dependencies){}", scope_suffix),
                    lines,
                    Some("Remaining cycles may be barrel re-exports; confirm before refactoring."),
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[high] Cycles (file dependencies){}", scope_suffix),
                    truncated,
                    Some("Remaining cycles may be barrel re-exports; confirm before refactoring."),
                ));
            }
        }

        if !budget.exhausted() {
            let lines = project::dead_exports(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[high] Dead exports (no in-file or external use){}", scope_suffix),
                    lines,
                    Some("SCIP may miss dynamic loading (loadFiles, GraphQL) and default-export object members — verify with rdeps/rg before deleting."),
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[high] Dead exports (no in-file or external use){}", scope_suffix),
                    truncated,
                    Some("SCIP may miss dynamic loading (loadFiles, GraphQL) and default-export object members — verify with rdeps/rg before deleting."),
                ));
            }
        }

        if !budget.exhausted() {
            let lines = project::stale_types(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[high] Stale types (no external consumers){}", scope_suffix),
                    lines,
                    Some("No cross-file refs in the index — may still be used in-file or as a type-only shape."),
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[high] Stale types (no external consumers){}", scope_suffix),
                    truncated,
                    Some("No cross-file refs in the index — may still be used in-file or as a type-only shape."),
                ));
            }
        }

        if !budget.exhausted() {
            let lines =
                project::unreferenced_symbols(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[high] Unreferenced symbols (no refs){}", scope_suffix),
                    lines,
                    Some("No mentions in the index — symbols may still run via dynamic import or side-effect registration."),
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[high] Unreferenced symbols (no refs){}", scope_suffix),
                    truncated,
                    Some("No mentions in the index — symbols may still run via dynamic import or side-effect registration."),
                ));
            }
        }
    }

    // Medium priority checks
    if priorities
        .map(|p| p.contains(&Priority::Medium))
        .unwrap_or(true)
    {
        if !budget.exhausted() {
            let lines = project::same_file_only(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[medium] Same-file only (in-file use, not exported){}", scope_suffix),
                    lines,
                    Some("Referenced only in the defining file — often handlers or private helpers, not dead exports."),
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[medium] Same-file only (in-file use, not exported){}", scope_suffix),
                    truncated,
                    Some("Referenced only in the defining file — often handlers or private helpers, not dead exports."),
                ));
            }
        }
    }

    // Low priority checks
    if priorities
        .map(|p| p.contains(&Priority::Low))
        .unwrap_or(true)
    {
        if !budget.exhausted() {
            let lines = project::bottlenecks(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[low] Bottlenecks (fan-in x fan-out){}", scope_suffix),
                    lines,
                    None,
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[low] Bottlenecks (fan-in x fan-out){}", scope_suffix),
                    truncated,
                    None,
                ));
            }
        }

        if !budget.exhausted() {
            let lines = project::hotspots(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[low] Hotspots (most referenced){}", scope_suffix),
                    lines,
                    None,
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[low] Hotspots (most referenced){}", scope_suffix),
                    truncated,
                    None,
                ));
            }
        }

        if !budget.exhausted() {
            let lines = project::symbols_test_only_consumers(
                db,
                budget.remaining,
                include_tests,
                path_scope,
            );
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!(
                        "[low] Test-only consumers (index may miss same-file calls){}",
                        scope_suffix
                    ),
                    lines,
                    None,
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!(
                        "[low] Test-only consumers (index may miss same-file calls){}",
                        scope_suffix
                    ),
                    truncated,
                    None,
                ));
            }
        }

        if !budget.exhausted() {
            let lines = project::top_coupling(db, budget.remaining, include_tests, path_scope);
            if lines.len() == 1 && lines[0] == "(none)" {
                sections.push(common::section(
                    &format!("[low] Top coupling (file pairs){}", scope_suffix),
                    lines,
                    None,
                ));
            } else {
                let truncated = lines[..lines.len().min(budget.remaining)].to_vec();
                budget.consume(truncated.len());
                sections.push(common::section(
                    &format!("[low] Top coupling (file pairs){}", scope_suffix),
                    truncated,
                    None,
                ));
            }
        }
    }

    Ok(sections)
}

pub fn analyze_target(
    db: &Connection,
    target: &str,
    path_scope: Option<&str>,
    limit: usize,
    include_tests: bool,
    priorities: Option<&[Priority]>,
) -> Result<Vec<Section>> {
    use targets::AnalyzeKind;

    // Use proper target resolution like Python
    let project_root = std::env::current_dir()?;
    let resolved = targets::resolve_analyze_target(db, target, &project_root, path_scope)?;

    let mut sections = Vec::new();

    match resolved.kind {
        AnalyzeKind::Dir => {
            // Directory target - run project checks scoped to directory
            let scope = resolved.scope.as_deref().unwrap_or("");
            let mut budget = RowBudget::new(limit);
            let project_sections = analyze_project_with_budget(
                db,
                Some(scope),
                limit,
                include_tests,
                priorities,
                &mut budget,
            )?;
            sections.extend(project_sections);

            // List files in directory and add summary section
            let files = targets::list_dir_files(db, scope, include_tests);
            let total = files.len();

            // Truncate to MAX_DIR_FILES if needed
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

            // Run file-level checks for each file
            for path in files_to_show {
                if budget.exhausted() {
                    break;
                }
                let file_sections = file::run_all(db, path, limit, None, Some(&mut budget));
                sections.extend(file_sections);
            }
        }
        AnalyzeKind::File => {
            // File target - run project checks scoped to file, then file checks
            let scope = resolved.scope.as_deref().unwrap_or("");
            let mut budget = RowBudget::new(limit);
            let project_sections = analyze_project_with_budget(
                db,
                Some(scope),
                limit,
                include_tests,
                priorities,
                &mut budget,
            )?;
            sections.extend(project_sections);

            // Run file-level checks if budget not exhausted
            if !budget.exhausted() {
                let file_sections = file::run_all(db, scope, limit, None, Some(&mut budget));
                sections.extend(file_sections);
            }
        }
        AnalyzeKind::Symbol => {
            // Symbol target - resolve symbol and run symbol checks
            let symbol_name = resolved.symbol_name.as_deref().unwrap_or(target);
            let symbols =
                crate::queries::resolve_symbol(db, symbol_name, None, Some(1), path_scope)?;
            if let Some((symbol_id, _, _)) = symbols.first() {
                let symbol_sections = symbol::run_all(db, *symbol_id, limit, None);
                sections.extend(symbol_sections);
            }
        }
    }

    Ok(sections)
}
