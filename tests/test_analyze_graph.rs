mod analyze_db;

use scip_cli::analyze::graph::{fetch_file_edges, find_longer_cycles};

use analyze_db::AnalyzeDbBuilder;

#[test]
fn test_three_node_cycle() {
    let edges = vec![
        ("a.ts".into(), "b.ts".into()),
        ("b.ts".into(), "c.ts".into()),
        ("c.ts".into(), "a.ts".into()),
    ];
    let lines = find_longer_cycles(&edges, 8, 10);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("a.ts"));
    assert!(lines[0].contains("b.ts"));
    assert!(lines[0].contains("c.ts"));
}

#[test]
fn test_two_node_skipped() {
    let edges = vec![
        ("a.ts".into(), "b.ts".into()),
        ("b.ts".into(), "a.ts".into()),
    ];
    assert!(find_longer_cycles(&edges, 8, 10).is_empty());
}

#[test]
fn test_mini_codebase_no_long_cycles() {
    let mut b = AnalyzeDbBuilder::new();
    let sym_x = b.define("src/cycle/a.ts", "alpha", 0, 10);
    let sym_y = b.define("src/cycle/b.ts", "beta", 0, 10);
    b.reference("src/cycle/a.ts", sym_y);
    b.reference("src/cycle/b.ts", sym_x);
    let conn = b.finish();
    let edges = fetch_file_edges(&conn);
    assert!(find_longer_cycles(&edges, 8, 10).is_empty());
}

#[test]
fn test_fetch_edges_skips_type_and_interface_symbols() {
    let mut b = AnalyzeDbBuilder::new();
    let t_a = b.define_type("src/types/a.ts", "AType", 0, 5);
    let t_b = b.define_type("src/types/b.ts", "BType", 0, 5);
    b.reference("src/types/a.ts", t_b);
    b.reference("src/types/b.ts", t_a);
    let conn = b.finish();
    assert!(fetch_file_edges(&conn).is_empty());
}

#[test]
fn test_fetch_edges_keeps_runtime_symbols() {
    let mut b = AnalyzeDbBuilder::new();
    let sym_b = b.define("src/runtime/b.ts", "runB", 0, 10);
    let sym_a = b.define("src/runtime/a.ts", "runA", 0, 10);
    b.reference("src/runtime/a.ts", sym_b);
    b.reference("src/runtime/b.ts", sym_a);
    let conn = b.finish();
    let edges = fetch_file_edges(&conn);
    assert!(edges.contains(&("src/runtime/a.ts".into(), "src/runtime/b.ts".into())));
    assert!(edges.contains(&("src/runtime/b.ts".into(), "src/runtime/a.ts".into())));
}

#[test]
fn test_fetch_edges_skips_module_only_barrel_edges() {
    let mut b = AnalyzeDbBuilder::new();
    let mod_a = b.define_module("src/barrel/a.ts");
    let mod_b = b.define_module("src/barrel/b.ts");
    b.reference("src/barrel/a.ts", mod_b);
    b.reference("src/barrel/b.ts", mod_a);
    let conn = b.finish();
    assert!(fetch_file_edges(&conn).is_empty());
}
