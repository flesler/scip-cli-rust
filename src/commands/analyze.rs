use crate::analyze;
use crate::analyze::live::{bind_live, reset_live};
use crate::paths::normalize_path_scope;
use crate::session;
use anyhow::Result;

pub use crate::analyze::project_include_tests;

pub fn project_path_scope_error(
    target: &Option<String>,
    path_scope: &Option<String>,
) -> Option<String> {
    if target.is_none() && path_scope.is_some() {
        Some(format!(
            "Error: use analyze {:?} for directory scope (not analyze --path)",
            path_scope.as_ref().unwrap()
        ))
    } else {
        None
    }
}

pub fn main(
    target: Option<String>,
    path: Option<String>,
    limit: usize,
    per_check_limit: Option<usize>,
    include_tests: bool,
    priority: Option<String>,
    check: Vec<String>,
) -> Result<()> {
    let (db, project_root) = session::setup()?;
    let path_scope = match path.as_deref() {
        None => None,
        Some(path_arg) => Some(normalize_path_scope(path_arg, &project_root)?),
    };

    if let Some(message) = project_path_scope_error(&target, &path_scope) {
        eprintln!("{}", message);
        std::process::exit(1);
    }

    let priorities = match analyze::parse_priorities(priority.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };

    let check_keys = match analyze::parse_checks(if check.is_empty() { None } else { Some(&check) })
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };

    let live_guard = bind_live(&db);
    let path_scope_ref = path_scope.as_deref();

    let sections = if let Some(target) = target {
        analyze::analyze_target(
            &db,
            &target,
            path_scope_ref,
            limit,
            include_tests,
            priorities.as_ref(),
            check_keys.as_ref(),
            per_check_limit,
        )?
    } else {
        analyze::analyze_project(
            &db,
            path_scope_ref,
            limit,
            include_tests,
            priorities.as_ref(),
            check_keys.as_ref(),
            per_check_limit,
        )?
    };
    reset_live(live_guard);

    for section in sections {
        println!("=== {} ===", section.title);
        if let Some(preface) = &section.preface {
            if !section.lines.iter().any(|l| l == "(none)") {
                println!("{}", preface);
            }
        }
        for line in &section.lines {
            println!("{}", line);
        }
        println!();
    }
    Ok(())
}
