mod analyze_db;

use analyze_db::AnalyzeDbBuilder;
use scip_cli::analyze::live::{bind_live, is_low_signal_dead_file, live_for, reset_live};

#[test]
fn test_is_low_signal_dead_file() {
    let mut b = AnalyzeDbBuilder::new();
    let (doc_id, _) = b.add_file("src/ui/widget.ts");
    b.define_module("src/ui/widget.ts");
    let db = b.finish();
    assert!(is_low_signal_dead_file(&db, doc_id));

    let mut typed = AnalyzeDbBuilder::new();
    typed.define_module("src/ui/button.ts");
    typed.define_type("src/ui/button.ts", "ButtonProps", 0, 10);
    let typed_db = typed.finish();
    let typed_doc: i64 = typed_db
        .query_row(
            "SELECT id FROM documents WHERE relative_path = ?1",
            ["src/ui/button.ts"],
            |row| row.get(0),
        )
        .unwrap();
    assert!(is_low_signal_dead_file(&typed_db, typed_doc));

    let mut mixed = AnalyzeDbBuilder::new();
    mixed.define_module("src/lib/api.ts");
    mixed.define("src/lib/api.ts", "register", 0, 10);
    let mixed_db = mixed.finish();
    let mixed_doc: i64 = mixed_db
        .query_row(
            "SELECT id FROM documents WHERE relative_path = ?1",
            ["src/lib/api.ts"],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!is_low_signal_dead_file(&mixed_db, mixed_doc));
}

#[test]
fn test_live_for_reuses_one_index_during_a_pass() {
    let db = AnalyzeDbBuilder::new().finish();
    let guard = bind_live(&db);
    let first = live_for(&db);
    let second = live_for(&db);
    assert_eq!(first.live_module_docs.len(), second.live_module_docs.len());
    assert_eq!(first.live_alias_bases.len(), second.live_alias_bases.len());
    reset_live(guard);
}

#[test]
fn test_nested_bind_live_reuses_same_index() {
    let db = AnalyzeDbBuilder::new().finish();
    let outer = bind_live(&db);
    let first_count = live_for(&db).live_module_docs.len();
    let inner = bind_live(&db);
    assert_eq!(live_for(&db).live_module_docs.len(), first_count);
    reset_live(inner);
    assert_eq!(live_for(&db).live_module_docs.len(), first_count);
    reset_live(outer);
    let unbound = live_for(&db);
    assert!(unbound.live_module_docs.len() >= first_count);
}

#[test]
fn test_live_for_does_not_reuse_index_for_a_different_db() {
    let db = AnalyzeDbBuilder::new().finish();
    let other = AnalyzeDbBuilder::new().finish();
    let guard = bind_live(&db);
    let bound_count = live_for(&db).live_module_docs.len();
    let other_count = live_for(&other).live_module_docs.len();
    assert_eq!(other_count, bound_count);
    reset_live(guard);
}
