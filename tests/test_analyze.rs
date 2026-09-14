mod analyze_db;

use std::collections::HashSet;

use analyze_db::{mini_codebase_db, AnalyzeDbBuilder};
use scip_cli::analyze::common::{
    analyze_noise, is_component_props_type, is_test_path, stale_type_noise,
};
use scip_cli::analyze::file as file_checks;
use scip_cli::analyze::project as project_checks;
use scip_cli::analyze::sections::{Priority, RowBudget, TRUNCATION_LINE};

#[test]
fn test_is_test_path() {
    assert!(is_test_path("tests/test_foo.py"));
    assert!(is_test_path("src/foo.test.ts"));
    assert!(is_test_path("src/foo.spec.tsx"));
    assert!(is_test_path("pkg/__tests__/bar.js"));
    assert!(is_test_path("src/foo.mocha.ts"));
    assert!(is_test_path("src/foo_test.ts"));
    assert!(is_test_path("src/lib/test-fixtures.ts"));
    assert!(is_test_path("pkg/__fixtures__/builders.ts"));
    assert!(is_test_path("pkg/__mocks__/fs.ts"));
    assert!(is_test_path("src/lib/test-mocks.ts"));
    assert!(!is_test_path("scip_cli/queries.py"));
}

#[test]
fn test_skips_tests_and_private() {
    assert!(analyze_noise(
        "tests/test_foo.py",
        "scip-python x `t.py`/helper().",
        false
    ));
    assert!(analyze_noise(
        "scip_cli/foo.py",
        "scip-python x `t.py`/_helper().",
        false
    ));
    assert!(!analyze_noise(
        "scip_cli/foo.py",
        "scip-python x `t.py`/helper().",
        false
    ));
}

#[test]
fn test_include_tests_keeps_test_paths() {
    assert!(!analyze_noise(
        "tests/test_foo.py",
        "scip-python x `t.py`/helper().",
        true
    ));
    assert!(analyze_noise(
        "tests/test_foo.py",
        "scip-python x `t.py`/_helper().",
        true
    ));
}

#[test]
fn test_component_props_stale_noise() {
    let sym = "scip-typescript npm x 1.0 src/ui/`Button.ts`/ButtonProps#";
    assert!(is_component_props_type(sym));
    assert!(!is_component_props_type(
        "scip-typescript npm x 1.0 src/`t.ts`/Options#"
    ));
}

#[test]
fn test_skips_analyze_dashboard_runners() {
    let sym = "scip-python x `project.py`/bottlenecks().";
    assert!(analyze_noise("scip_cli/analyze/project.py", sym, false));
}

#[test]
fn test_stale_type_noise_for_dataclasses() {
    assert!(stale_type_noise(
        "scip_cli/config.py",
        "scip-python x `config.py`/ProjectSettings#",
        0
    ));
    assert!(!stale_type_noise(
        "scip_cli/config.py",
        "scip-python x `config.py`/ProjectSettings#",
        1
    ));
}

#[test]
fn test_run_all_global_limit_stops_early() {
    let db = mini_codebase_db();
    let sections = project_checks::run_all(&db, 3, false, None, None, None, None, None);
    let mut data_rows = 0;
    for section in &sections {
        if section.title.starts_with("[note]") {
            continue;
        }
        if section.lines == vec!["(none)"] {
            continue;
        }
        data_rows += section
            .lines
            .iter()
            .filter(|line| *line != TRUNCATION_LINE)
            .count();
    }
    assert!(data_rows <= 3);
    assert!(sections.iter().any(|s| s.title.starts_with("[note]")));
}

#[test]
fn test_run_all_per_check_limit_spreads_budget() {
    let db = mini_codebase_db();
    let sections = project_checks::run_all(&db, 20, false, None, None, None, None, Some(1));
    let hit_sections: Vec<Vec<String>> = sections
        .iter()
        .filter(|s| s.lines != vec!["(none)"] && !s.title.starts_with("[note]"))
        .map(|s| {
            s.lines
                .iter()
                .filter(|line| *line != TRUNCATION_LINE)
                .cloned()
                .collect()
        })
        .collect();
    assert!(!hit_sections.is_empty());
    assert!(hit_sections.iter().all(|lines| lines.len() <= 1));
    assert!(hit_sections.len() > 1);
    assert!(sections
        .iter()
        .any(|s| s.lines.contains(&TRUNCATION_LINE.to_string())));
}

#[test]
fn test_run_all_returns_nine_sections_without_duplicate_unreferenced() {
    let db = mini_codebase_db();
    let sections = project_checks::run_all(&db, 500, false, None, None, None, None, None);
    assert_eq!(sections.len(), 9);
    let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles.iter().filter(|t| t.contains("[low]")).count(), 4);
    assert_eq!(titles.iter().filter(|t| t.contains("[medium]")).count(), 1);
    assert!(!titles.iter().any(|t| t.contains("Unreferenced symbols")));
    assert!(titles.iter().any(|t| t.contains("Dead exports")));
    assert!(titles[0].starts_with("[high]"));
    assert!(titles[0].contains("Cycles"));
    assert!(titles.last().unwrap().starts_with("[low]"));
    assert!(titles.last().unwrap().contains("Top coupling"));
}

#[test]
fn test_unreferenced_runs_when_dead_exports_off() {
    let db = mini_codebase_db();
    let check_keys = HashSet::from(["unreferenced".to_string()]);
    let sections =
        project_checks::run_all(&db, 20, false, None, None, None, Some(&check_keys), None);
    assert_eq!(sections.len(), 1);
    assert!(sections[0].title.contains("Unreferenced"));
}

#[test]
fn test_dead_exports_preface_when_hits() {
    let db = mini_codebase_db();
    let sections = project_checks::run_all(&db, 20, false, None, None, None, None, None);
    let dead = sections.iter().find(|s| s.title.contains("Dead exports"));
    assert!(dead.is_some());
    let dead = dead.unwrap();
    if dead.lines != vec!["(none)"] {
        assert!(dead.preface.is_some());
        let preface = dead.preface.as_ref().unwrap();
        assert!(preface.contains("rdeps"));
        assert!(preface.contains("STEM"));
    }
}

#[test]
fn test_run_all_high_priority_only() {
    let db = mini_codebase_db();
    let priorities = HashSet::from([Priority::High]);
    let sections =
        project_checks::run_all(&db, 500, false, None, Some(&priorities), None, None, None);
    assert_eq!(sections.len(), 4);
    assert!(sections.iter().all(|s| s.title.contains("[high]")));
}

#[test]
fn test_dead_files_preface_when_hits() {
    let db = mini_codebase_db();
    let check_keys = HashSet::from(["dead_files".to_string()]);
    let sections =
        project_checks::run_all(&db, 20, false, None, None, None, Some(&check_keys), None);
    assert_eq!(sections.len(), 1);
    assert!(sections[0].title.contains("Dead files"));
    if sections[0].lines != vec!["(none)"] {
        let preface = sections[0].preface.as_ref().unwrap();
        assert!(preface.contains("STEM"));
        assert!(preface.contains("rg -F"));
    }
}

#[test]
fn test_dead_files_skips_module_and_type_only_docs() {
    let mut b = AnalyzeDbBuilder::new();
    b.define_module("src/ui/widget.ts");
    b.define_type("src/ui/widget.ts", "WidgetProps", 0, 10);
    let db = b.finish();
    let lines = project_checks::dead_files(&db, 20, false, None);
    assert!(!lines.contains(&"src/ui/widget.ts".to_string()));
}

#[test]
fn test_dead_files_skips_live_module_import() {
    let mut b = AnalyzeDbBuilder::new();
    let mod_sym = b.define_module("src/pkg/mod.ts");
    b.reference("src/entry.ts", mod_sym);
    let db = b.finish();
    let lines = project_checks::dead_files(&db, 20, false, None);
    assert!(!lines.contains(&"src/pkg/mod.ts".to_string()));
}

#[test]
fn test_dead_files_skips_migration_loader_paths() {
    let mut b = AnalyzeDbBuilder::new();
    b.define("src/db/migrations/001_init.ts", "up", 0, 10);
    b.define("src/orphan.ts", "orphanFn", 0, 10);
    let lines = project_checks::dead_files(&b.finish(), 20, false, None);
    assert!(lines.contains(&"src/orphan.ts".to_string()));
    assert!(!lines.iter().any(|line| line.contains("migrations/")));
}

#[test]
fn test_dead_files_does_not_skip_job_layout_paths() {
    let mut b = AnalyzeDbBuilder::new();
    b.define("src/jobs/tasks/cleanup.ts", "helper", 0, 10);
    let lines = project_checks::dead_files(&b.finish(), 20, false, None);
    assert!(lines.contains(&"src/jobs/tasks/cleanup.ts".to_string()));
}

#[test]
fn test_run_all_includes_coupling_and_skips_unreferenced_in_file() {
    let db = mini_codebase_db();
    let sections = file_checks::run_all(&db, "src/lib.ts", 500, None, None, None, None);
    let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
    assert!(titles.iter().any(|t| t.contains("Coupling partners")));
    assert!(!titles.iter().any(|t| t.contains("Unreferenced in file")));
    assert!(titles.iter().any(|t| t.contains("Dead exports in file")));
}

#[test]
fn test_unreferenced_in_file_runs_when_dead_in_file_off() {
    let db = mini_codebase_db();
    let check_keys = HashSet::from(["unreferenced".to_string()]);
    let sections = file_checks::run_all(&db, "src/lib.ts", 20, None, None, Some(&check_keys), None);
    assert_eq!(sections.len(), 1);
    assert!(sections[0].title.contains("Unreferenced in file"));
}

#[test]
fn test_one_live_index_across_project_and_file_when_bound() {
    use scip_cli::analyze::live::{bind_live, reset_live, test_new_count, test_reset_new_count};

    test_reset_new_count();
    let db = mini_codebase_db();
    let guard = bind_live(&db);
    let mut budget = RowBudget::new(500);
    project_checks::run_all(&db, 500, false, None, None, Some(&mut budget), None, None);
    file_checks::run_all(&db, "src/lib.ts", 500, None, Some(&mut budget), None, None);
    reset_live(guard);
    assert_eq!(test_new_count(), 1);
}
