//! Benchmark key queries on scaled :memory: DB.
//!
//! Excluded from default `cargo test` (#[ignore]). Run via::
//!
//!     scripts/bench.sh
//!     cargo test --test test_bench_queries -- --ignored --nocapture

mod bench_db;

use std::time::Instant;

use bench_db::scaled_bench_db;
use rusqlite::Connection;
use scip_cli::analyze::project as project_checks;
use scip_cli::queries::{get_file_symbols, get_importer_paths, resolve_file, resolve_symbol};

fn bench_query<F>(name: &str, mut f: F)
where
    F: FnMut(),
{
    const WARMUP: usize = 1;
    const RUNS: usize = 3;
    for _ in 0..WARMUP {
        f();
    }
    let mut times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        f();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[RUNS / 2];
    println!("BENCH:{}:{:.2}", name, median);
}

fn bench_db() -> Connection {
    scaled_bench_db(42)
}

#[test]
#[ignore]
fn bench_resolve_symbol_bare() {
    let db = bench_db();
    bench_query("resolve_symbol_bare", || {
        resolve_symbol(&db, "func0", None, Some(10), None).unwrap();
    });
}

#[test]
#[ignore]
fn bench_resolve_symbol_qualified() {
    let db = bench_db();
    bench_query("resolve_symbol_qualified", || {
        resolve_symbol(&db, "Class0.method0", None, Some(10), None).unwrap();
    });
}

#[test]
#[ignore]
fn bench_resolve_file_exact() {
    let db = bench_db();
    bench_query("resolve_file_exact", || {
        resolve_file(&db, "src/module00/file000.ts", None).unwrap();
    });
}

#[test]
#[ignore]
fn bench_resolve_file_basename() {
    let db = bench_db();
    bench_query("resolve_file_basename", || {
        resolve_file(&db, "file000.ts", None).unwrap();
    });
}

#[test]
#[ignore]
fn bench_resolve_file_fuzzy() {
    let db = bench_db();
    bench_query("resolve_file_fuzzy", || {
        resolve_file(&db, "file000", None).unwrap();
    });
}

#[test]
#[ignore]
fn bench_get_file_symbols() {
    let db = bench_db();
    bench_query("get_file_symbols", || {
        get_file_symbols(&db, "src/module00/file000.ts", Some(100)).unwrap();
    });
}

#[test]
#[ignore]
fn bench_get_importer_paths() {
    let db = bench_db();
    let symbols = get_file_symbols(&db, "src/module00/file000.ts", Some(1)).unwrap();
    if let Some((sym_id, _, _, _, _)) = symbols.first() {
        bench_query("get_importer_paths", || {
            get_importer_paths(&db, &[*sym_id], "src/module00/file000.ts", None).unwrap();
        });
    }
}

#[test]
#[ignore]
fn bench_analyze_hotspots() {
    let db = bench_db();
    bench_query("analyze_hotspots", || {
        project_checks::hotspots(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_bottlenecks() {
    let db = bench_db();
    bench_query("analyze_bottlenecks", || {
        project_checks::bottlenecks(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_cycles() {
    let db = bench_db();
    bench_query("analyze_cycles", || {
        project_checks::cycles(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_dead_exports() {
    let db = bench_db();
    bench_query("analyze_dead_exports", || {
        project_checks::dead_exports(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_dead_exports_limit5() {
    let db = bench_db();
    bench_query("analyze_dead_exports_limit5", || {
        project_checks::dead_exports(&db, 5, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_dead_files() {
    let db = bench_db();
    bench_query("analyze_dead_files", || {
        project_checks::dead_files(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_dead_files_limit5() {
    let db = bench_db();
    bench_query("analyze_dead_files_limit5", || {
        project_checks::dead_files(&db, 5, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_stale_types() {
    let db = bench_db();
    bench_query("analyze_stale_types", || {
        project_checks::stale_types(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_unreferenced() {
    let db = bench_db();
    bench_query("analyze_unreferenced", || {
        project_checks::unreferenced_symbols(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_same_file_only() {
    let db = bench_db();
    bench_query("analyze_same_file_only", || {
        project_checks::same_file_only(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_test_only_limit5() {
    let db = bench_db();
    bench_query("analyze_test_only_limit5", || {
        project_checks::symbols_test_only_consumers(&db, 5, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_top_coupling() {
    let db = bench_db();
    bench_query("analyze_top_coupling", || {
        project_checks::top_coupling(&db, 25, false, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_run_all() {
    let db = bench_db();
    bench_query("analyze_run_all", || {
        project_checks::run_all(&db, 25, false, None, None, None, None, None);
    });
}

#[test]
#[ignore]
fn bench_analyze_run_all_per_check_limit() {
    let db = bench_db();
    bench_query("analyze_run_all_per_check_limit", || {
        project_checks::run_all(&db, 40, false, None, None, None, None, Some(5));
    });
}

#[test]
#[ignore]
fn bench_analyze_cycles_limit5() {
    let db = bench_db();
    bench_query("analyze_cycles_limit5", || {
        project_checks::cycles(&db, 5, false, None);
    });
}
