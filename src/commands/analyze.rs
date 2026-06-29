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
        println!("\n{}", section.title);
        println!("{}", "=".repeat(section.title.len()));
        if let Some(preface) = &section.preface {
            println!("{}", preface);
        }
        for line in &section.lines {
            println!("{}", line);
        }
    }

    Ok(())
}
