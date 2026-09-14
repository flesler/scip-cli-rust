mod analyze_db;

use analyze_db::AnalyzeDbBuilder;
use scip_cli::analyze::live::{
    bind_live, is_low_signal_dead_file, live_for, reset_live, test_new_count, test_reset_new_count,
};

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
    test_reset_new_count();
    let db = AnalyzeDbBuilder::new().finish();
    let guard = bind_live(&db);
    let first = live_for(&db);
    let second = live_for(&db);
    assert_eq!(first.live_module_docs, second.live_module_docs);
    assert_eq!(first.live_alias_bases, second.live_alias_bases);
    reset_live(guard);
    assert_eq!(test_new_count(), 1);
}

#[test]
fn test_nested_bind_live_reuses_same_index() {
    test_reset_new_count();
    let db = AnalyzeDbBuilder::new().finish();
    let outer = bind_live(&db);
    let first = live_for(&db);
    let inner = bind_live(&db);
    let nested = live_for(&db);
    assert_eq!(first.live_module_docs, nested.live_module_docs);
    assert_eq!(first.live_alias_bases, nested.live_alias_bases);
    reset_live(inner);
    assert_eq!(live_for(&db).live_module_docs, first.live_module_docs);
    reset_live(outer);
    assert_eq!(test_new_count(), 1);
    let unbound = live_for(&db);
    assert_eq!(unbound.live_module_docs, first.live_module_docs);
}

#[test]
fn test_live_for_does_not_reuse_index_for_a_different_db() {
    test_reset_new_count();
    let db = AnalyzeDbBuilder::new().finish();
    let other = AnalyzeDbBuilder::new().finish();
    let guard = bind_live(&db);
    let _bound = live_for(&db);
    let _other = live_for(&other);
    reset_live(guard);
    assert_eq!(test_new_count(), 2);
}
