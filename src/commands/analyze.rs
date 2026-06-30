use crate::analyze;
use crate::session;
use anyhow::Result;

pub fn main(
    target: Option<String>,
    path: Option<String>,
    limit: usize,
    include_tests: bool,
    priority: Option<String>,
) -> Result<()> {
    // Validate priority parameter
    if let Some(ref p) = priority {
        for part in p.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !["high", "medium", "low"].contains(&trimmed) {
                eprintln!("Invalid priority: {}", trimmed);
                std::process::exit(1);
            }
        }
    }

    // Reject --path for analyze (Python doesn't support it)
    if path.is_some() {
        eprintln!("analyze does not support --path");
        std::process::exit(1);
    }

    let (db, _project_root) = session::setup()?;
    let path_scope = path.as_deref();

    let priorities = priority.as_deref().map(|p| {
        p.split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| match s {
                "high" => analyze::Priority::High,
                "medium" => analyze::Priority::Medium,
                "low" => analyze::Priority::Low,
                _ => analyze::Priority::Medium,
            })
            .collect::<Vec<_>>()
    });

    let sections = if let Some(target) = target {
        analyze::analyze_target(
            &db,
            &target,
            path_scope,
            limit,
            include_tests,
            priorities.as_deref(),
        )?
    } else {
        analyze::analyze_project(&db, path_scope, limit, include_tests, priorities.as_deref())?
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
