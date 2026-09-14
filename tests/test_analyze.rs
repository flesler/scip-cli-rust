mod analyze_db;

use std::collections::HashSet;

use analyze_db::{mini_codebase_db, AnalyzeDbBuilder};
use scip_cli::analyze::common::{
    analyze_noise, collect_from_iterable, is_component_props_type, is_test_path, stale_type_noise,
};
use scip_cli::analyze::file as file_checks;
use scip_cli::analyze::project as project_checks;
use scip_cli::analyze::project_include_tests;
use scip_cli::analyze::sections::{
    parse_checks, parse_priorities, preface_for, Priority, RowBudget, TRUNCATION_LINE,
};
use scip_cli::analyze::symbol as symbol_checks;
use scip_cli::analyze::targets::{list_dir_files, resolve_analyze_target};
use scip_cli::commands::analyze::project_path_scope_error;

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

#[test]
fn test_collect_from_iterable_stops_at_limit() {
    let candidates = vec!["a".to_string(), "skip".to_string(), "b".to_string()];
    let lines = collect_from_iterable(2, candidates, |candidate| {
        if candidate == "skip" {
            None
        } else {
            Some(candidate.to_string())
        }
    });
    assert_eq!(lines, vec!["a", "b"]);
}

#[test]
fn test_hotspots_finds_foo_like_hub() {
    let db = mini_codebase_db();
    let lines = project_checks::hotspots(&db, 5, false, None);
    assert!(lines.iter().any(|line| line.contains("foo")));
}

#[test]
fn test_hotspots_scoped_to_directory() {
    let db = mini_codebase_db();
    let all_lines = project_checks::hotspots(&db, 20, false, None);
    let scoped = project_checks::hotspots(&db, 20, false, Some("src/cycle"));
    assert!(!scoped.is_empty());
    assert!(scoped.iter().all(|line| line.contains("cycle/")));
    assert!(scoped.len() <= all_lines.len());
}

#[test]
fn test_cycles_scoped_to_directory() {
    let db = mini_codebase_db();
    let lines = project_checks::cycles(&db, 10, false, Some("src/cycle"));
    assert!(lines
        .iter()
        .any(|line| { line.contains("cycle/a.ts") && line.contains("cycle/b.ts") }));
}

#[test]
fn test_cycles_finds_mutual_dependency() {
    let db = mini_codebase_db();
    let lines = project_checks::cycles(&db, 10, false, None);
    assert!(lines
        .iter()
        .any(|line| { line.contains("cycle/a.ts") && line.contains("cycle/b.ts") }));
}

#[test]
fn test_cycles_ignores_type_only_mutual_imports() {
    let mut b = AnalyzeDbBuilder::new();
    let t_a = b.define_type("src/types/a.ts", "AType", 0, 5);
    let t_b = b.define_type("src/types/b.ts", "BType", 0, 5);
    b.reference("src/types/a.ts", t_b);
    b.reference("src/types/b.ts", t_a);
    let lines = project_checks::cycles(&b.finish(), 10, false, None);
    assert!(!lines
        .iter()
        .any(|line| { line.contains("types/a.ts") && line.contains("types/b.ts") }));
}

#[test]
fn test_cycles_keeps_runtime_mutual_imports() {
    let mut b = AnalyzeDbBuilder::new();
    let sym_b = b.define("src/runtime/b.ts", "runB", 0, 10);
    let sym_a = b.define("src/runtime/a.ts", "runA", 0, 10);
    b.reference("src/runtime/a.ts", sym_b);
    b.reference("src/runtime/b.ts", sym_a);
    let lines = project_checks::cycles(&b.finish(), 10, false, None);
    assert!(lines
        .iter()
        .any(|line| { line.contains("runtime/a.ts") && line.contains("runtime/b.ts") }));
}

#[test]
fn test_dead_exports_includes_orphan() {
    let db = mini_codebase_db();
    let lines = project_checks::dead_exports(&db, 20, false, None);
    assert!(lines
        .iter()
        .any(|line| line.contains("Orphan") || line.contains("deadFn")));
}

#[test]
fn test_unreferenced_finds_orphan() {
    let db = mini_codebase_db();
    let lines = project_checks::unreferenced_symbols(&db, 20, false, None);
    assert!(lines.iter().any(|line| line.contains("Orphan")));
    assert!(!lines.iter().any(|line| line.contains("foo")));
}

#[test]
fn test_same_file_only_finds_helper() {
    let db = mini_codebase_db();
    let lines = project_checks::same_file_only(&db, 20, false, None);
    assert!(lines.iter().any(|line| line.contains("sameFileHelper")));
    assert!(!lines.iter().any(|line| line.contains("Orphan")));
}

#[test]
fn test_test_only_symbols() {
    let db = mini_codebase_db();
    let lines = project_checks::symbols_test_only_consumers(&db, 20, false, None);
    assert!(lines.iter().any(|line| line.contains("testOnlyFn")));
    assert!(!lines.iter().any(|line| line.contains("moduleUsed")));
}

#[test]
fn test_run_all_check_keys_only() {
    let db = mini_codebase_db();
    let check_keys = HashSet::from(["cycles".to_string()]);
    let sections =
        project_checks::run_all(&db, 500, false, None, None, None, Some(&check_keys), None);
    assert_eq!(sections.len(), 1);
    assert!(sections[0].title.contains("Cycles"));
}

#[test]
fn test_run_all_check_and_priority_and() {
    let db = mini_codebase_db();
    let priorities = HashSet::from([Priority::High]);
    let check_keys = HashSet::from(["cycles".to_string(), "hotspots".to_string()]);
    let sections = project_checks::run_all(
        &db,
        500,
        false,
        None,
        Some(&priorities),
        None,
        Some(&check_keys),
        None,
    );
    assert_eq!(sections.len(), 1);
    assert!(sections[0].title.contains("Cycles"));
}

#[test]
fn test_dead_files_empty_rdeps() {
    let mut b = AnalyzeDbBuilder::new();
    let used = b.define("src/used.ts", "usedFn", 0, 10);
    b.reference("src/entry.ts", used);
    b.define("src/orphan.ts", "orphanFn", 0, 10);
    b.define("tests/orphan.spec.ts", "testHelper", 0, 10);
    let db = b.finish();
    let lines = project_checks::dead_files(&db, 20, false, None);
    assert!(lines.contains(&"src/orphan.ts".to_string()));
    assert!(lines.contains(&"src/entry.ts".to_string()));
    assert!(!lines.contains(&"src/used.ts".to_string()));
    assert!(!lines.iter().any(|line| line.contains("orphan.spec.ts")));
    let with_tests = project_checks::dead_files(&db, 20, true, None);
    assert!(with_tests
        .iter()
        .any(|line| line.contains("orphan.spec.ts")));
}

#[test]
fn test_change_surface_lists_exports() {
    let db = mini_codebase_db();
    let lines = file_checks::change_surface(&db, "src/lib.ts", 10);
    assert!(lines.iter().any(|line| line.contains("foo")));
}

#[test]
fn test_unused_imports_finds_never_used() {
    let db = mini_codebase_db();
    let lines = file_checks::unused_imports(&db, "src/importer.ts", 10);
    assert!(lines.iter().any(|line| line.contains("deadFn")));
}

#[test]
fn test_file_consumers_lists_consumer() {
    let db = mini_codebase_db();
    let lines = file_checks::file_consumers(&db, "src/lib.ts", 10);
    assert!(lines.iter().any(|line| line.contains("consumer.ts")));
}

#[test]
fn test_same_file_helper_not_in_dead_exports() {
    let db = mini_codebase_db();
    let dead = project_checks::dead_exports(&db, 20, false, None);
    assert!(!dead.iter().any(|line| line.contains("sameFileHelper")));
    let same = project_checks::same_file_only(&db, 20, false, None);
    assert!(same.iter().any(|line| line.contains("sameFileHelper")));
}

#[test]
fn test_same_file_only_skips_dynamic_load_modules() {
    let mut b = AnalyzeDbBuilder::new();
    let handler = b.define("src/rules/handler.ts", "onEvent", 0, 10);
    b.reference("src/rules/handler.ts", handler);
    let lines = project_checks::same_file_only(&b.finish(), 20, false, None);
    assert!(!lines.iter().any(|line| line.contains("onEvent")));
}

#[test]
fn test_false_positive_prefaces_match_python() {
    let dead = preface_for("dead_exports").unwrap();
    assert!(dead.contains("rdeps"));
    assert!(dead.contains("rg -F STEM"));
    let test_only = preface_for("test_only").unwrap();
    assert!(test_only.contains("rg -F STEM"));
    let cycles = preface_for("cycles").unwrap();
    assert!(!cycles.contains("rg -F STEM"));
}

#[test]
fn test_parse_priorities() {
    assert!(parse_priorities(None).unwrap().is_none());
    assert_eq!(
        parse_priorities(Some("high")).unwrap(),
        Some(HashSet::from([Priority::High]))
    );
    assert_eq!(
        parse_priorities(Some("1,medium")).unwrap(),
        Some(HashSet::from([Priority::High, Priority::Medium]))
    );
}

#[test]
fn test_parse_checks() {
    assert!(parse_checks(None).is_ok());
    assert!(parse_checks(Some(&[])).unwrap().is_none());
    assert_eq!(
        parse_checks(Some(&["cycles".to_string()])).unwrap(),
        Some(HashSet::from(["cycles".to_string()]))
    );
    assert_eq!(
        parse_checks(Some(&["cycles,hotspots".to_string()])).unwrap(),
        Some(HashSet::from([
            "cycles".to_string(),
            "hotspots".to_string()
        ]))
    );
    assert!(parse_checks(Some(&["not_a_check".to_string()])).is_err());
}

#[test]
fn test_resolve_directory_from_index_prefix() {
    let db = mini_codebase_db();
    let resolved =
        resolve_analyze_target(&db, "src/cycle", std::path::Path::new("."), None).unwrap();
    assert_eq!(resolved.kind, scip_cli::analyze::targets::AnalyzeKind::Dir);
    assert_eq!(resolved.scope.as_deref(), Some("src/cycle"));
    let files = list_dir_files(&db, "src/cycle", false);
    assert_eq!(files, vec!["src/cycle/a.ts", "src/cycle/b.ts"]);
}

#[test]
fn test_resolve_single_file() {
    let db = mini_codebase_db();
    let resolved =
        resolve_analyze_target(&db, "src/lib.ts", std::path::Path::new("."), None).unwrap();
    assert_eq!(resolved.kind, scip_cli::analyze::targets::AnalyzeKind::File);
    assert_eq!(resolved.scope.as_deref(), Some("src/lib.ts"));
}

#[test]
fn test_resolve_symbol_when_not_file_or_dir() {
    let db = mini_codebase_db();
    let resolved = resolve_analyze_target(&db, "foo", std::path::Path::new("."), None).unwrap();
    assert_eq!(
        resolved.kind,
        scip_cli::analyze::targets::AnalyzeKind::Symbol
    );
    assert_eq!(resolved.symbol_name.as_deref(), Some("foo"));
}

#[test]
fn test_consumer_files_for_foo() {
    let db = mini_codebase_db();
    let foo_id: i64 = db
        .query_row(
            "SELECT id FROM global_symbols WHERE display_name = 'foo'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let lines = symbol_checks::consumer_files(&db, foo_id, 10);
    assert!(lines.iter().any(|line| line.contains("consumer.ts")));
}

#[test]
fn test_symbol_pressure_has_metrics() {
    let db = mini_codebase_db();
    let foo_id: i64 = db
        .query_row(
            "SELECT id FROM global_symbols WHERE display_name = 'foo'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let lines = symbol_checks::symbol_pressure(&db, foo_id);
    assert!(lines.iter().any(|line| line.contains("fan_in=")));
}

#[test]
fn test_def_context() {
    let db = mini_codebase_db();
    let foo_id: i64 = db
        .query_row(
            "SELECT id FROM global_symbols WHERE display_name = 'foo'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let lines = symbol_checks::def_context(&db, foo_id);
    assert!(lines.iter().any(|line| line.contains("kind=function")));
}

#[test]
fn test_symbol_run_all_returns_five_sections() {
    let db = mini_codebase_db();
    let foo_id: i64 = db
        .query_row(
            "SELECT id FROM global_symbols WHERE display_name = 'foo'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let sections = symbol_checks::run_all(&db, foo_id, 500, None, None, None, None);
    assert_eq!(sections.len(), 5);
}

#[test]
fn test_project_include_tests_for_test_file_path() {
    assert!(project_include_tests(false, Some("tests/test_foo.py")));
    assert!(!project_include_tests(false, Some("scip_cli/queries.py")));
    assert!(project_include_tests(true, Some("scip_cli/queries.py")));
}

#[test]
fn test_project_analyze_rejects_path_without_target() {
    let message = project_path_scope_error(&None, &Some("pkg".to_string()));
    assert!(message.is_some());
    assert!(message.unwrap().contains("not analyze --path"));
    assert!(project_path_scope_error(&Some("pkg".to_string()), &Some("pkg".to_string())).is_none());
}
