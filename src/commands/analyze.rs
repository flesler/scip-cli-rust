use crate::analyze;
use crate::session;
use anyhow::Result;

pub fn main(
    target: Option<String>,
    path: Option<String>,
    limit: usize,
    per_check_limit: Option<usize>,
    include_tests: bool,
    priority: Option<String>,
    check: Vec<String>,
) -> Result<()> {
    if path.is_some() {
        eprintln!("analyze does not support --path");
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

    let (db, _project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let sections = if let Some(target) = target {
        analyze::analyze_target(
            &db,
            &target,
            path_scope,
            limit,
            include_tests,
            priorities.as_ref(),
            check_keys.as_ref(),
            per_check_limit,
        )?
    } else {
        analyze::analyze_project(
            &db,
            path_scope,
            limit,
            include_tests,
            priorities.as_ref(),
            check_keys.as_ref(),
            per_check_limit,
        )?
    };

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
