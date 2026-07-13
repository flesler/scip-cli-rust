mod analyze_db;
mod common;
mod fixture_catalog;

use scip_cli::analyze::common::short_name;
use scip_cli::analyze::file;
use scip_cli::analyze::project;

use common::{open_index_db, require_indexed_fixture, run_cli};
use fixture_catalog::*;

fn contains(lines: &[String], name: &str) -> bool {
    lines.iter().any(|line| line.contains(name))
}

#[test]
fn test_lazy_default_export_not_dead() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let dead = project::dead_exports(&db, 50, false, None);
    assert!(!contains(&dead, FN_LAZY_PANEL));
    let in_file = file::dead_in_file(&db, LAZY_PANEL_FILE, 20);
    assert!(!contains(&in_file, FN_LAZY_PANEL));
}

#[test]
fn test_object_alias_export_not_dead() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let dead = project::dead_exports(&db, 50, false, None);
    assert!(!contains(&dead, FN_EVICT_ITEM));
}

#[test]
fn test_default_object_export_not_dead() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let dead = project::dead_exports(&db, 50, false, None);
    let same = project::same_file_only(&db, 50, false, None);
    assert!(!contains(&dead, FN_SEND));
    assert!(!contains(&same, FN_SEND));
}

#[test]
fn test_default_class_instance_not_dead() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let dead = project::dead_exports(&db, 50, false, None);
    let unref = project::unreferenced_symbols(&db, 50, false, None);
    let stale = project::stale_types(&db, 50, false, None);
    assert!(!contains(&dead, CLASS_INFERENCE_CLIENT));
    assert!(!contains(&unref, CLASS_INFERENCE_CLIENT));
    assert!(!contains(&stale, CLASS_INFERENCE_CLIENT));
}

#[test]
fn test_truly_dead_export_still_flagged() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let dead = project::dead_exports(&db, 50, false, None);
    assert!(contains(&dead, FN_ORPHAN_WIDGET));
}

#[test]
fn test_stale_type_same_file_extends_not_listed() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let stale = project::stale_types(&db, 50, false, None);
    assert!(!contains(&stale, TYPE_BASE_STREAM));
}

#[test]
fn test_stale_type_union_same_file_not_listed() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let stale = project::stale_types(&db, 50, false, None);
    assert!(!contains(&stale, TYPE_LABEL_FUNC));
}

#[test]
fn test_component_props_not_stale() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let stale = project::stale_types(&db, 50, false, None);
    assert!(!contains(&stale, TYPE_BUTTON_PROPS));
}

#[test]
fn test_opts_in_hooks_not_stale() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let stale_a = project::stale_types(&db, 50, false, Some(HOOK_A_FILE));
    assert!(!contains(&stale_a, TYPE_OPTS));
    let stale_b = project::stale_types(&db, 50, false, Some(HOOK_B_FILE));
    assert!(!contains(&stale_b, TYPE_OPTS));
}

#[test]
fn test_type_only_cycle_ignored() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let cycles = project::cycles(&db, 50, false, None);
    assert!(!cycles
        .iter()
        .any(|line| line.contains(TYPE_A_FILE) && line.contains(TYPE_B_FILE)));
}

#[test]
fn test_barrel_module_cycle_ignored() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let cycles = project::cycles(&db, 50, false, None);
    assert!(!cycles
        .iter()
        .any(|line| { line.contains(I18N_EN_FILE) && line.contains(I18N_INDEX_FILE) }));
}

#[test]
fn test_module_symbol_shows_module_label() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let db = open_index_db(fixture);
    let symbol: String = db
        .query_row(
            "SELECT gs.symbol FROM global_symbols gs
             JOIN defn_enclosing_ranges der ON der.symbol_id = gs.id
             JOIN documents d ON der.document_id = d.id
             WHERE d.relative_path = 'src/ui/menuModule.ts' AND gs.symbol LIKE '%/'
             LIMIT 1",
            [],
            |row| row.get(0),
        )
        .expect("module symbol row");
    assert_eq!(short_name(&symbol), "(module)");
}

#[test]
fn test_opts_ambiguous_refs_warns_with_counts() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let (code, _stdout, stderr) = run_cli(fixture, &["refs", TYPE_OPTS, "--limit", "5"]);
    assert_eq!(code, 0);
    assert!(stderr.contains("Ambiguous symbol"));
    assert!(stderr.contains("ext_refs="));
    assert!(stderr.contains(HOOK_A_FILE) || stderr.contains(HOOK_B_FILE));
}

#[test]
fn test_search_dedupes_collapsed_type_literal_fields() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };
    let (code, stdout, stderr) = run_cli(fixture, &["search", TYPE_ERROR_CODE, "--limit", "10"]);
    assert_eq!(code, 0, "search failed: {}", stderr);
    let lines: Vec<&str> = stdout.lines().filter(|ln| !ln.trim().is_empty()).collect();
    let unique: std::collections::HashSet<&str> = lines.iter().copied().collect();
    assert_eq!(
        lines.len(),
        unique.len(),
        "duplicate search lines:\n{stdout}"
    );
    assert!(
        lines
            .iter()
            .any(|ln| ln.contains(TYPE_ERROR_CODE) && !ln.contains("property")),
        "expected real ErrorCode type in output:\n{stdout}"
    );
    assert!(
        lines
            .iter()
            .any(|ln| { ln.contains(MUTATION_AGGREGATE_FILE) && ln.contains(FIELD_ERROR_CODE) }),
        "expected errorCode field in output:\n{stdout}"
    );
}
