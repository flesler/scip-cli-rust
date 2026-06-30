mod analyze_db;
mod perf_util;

use scip_cli::analyze::project;

use analyze_db::mini_codebase_db;
use perf_util::{median_elapsed, outliers_vs_median};

const CHECK_RATIO: f64 = 25.0;
const BASELINE_CHECKS: &[&str] = &["hotspots", "coupling", "stale_types", "dead_exports"];

type ProjectCheck = fn(&rusqlite::Connection, usize) -> Vec<String>;

#[test]
fn test_project_checks_not_dramatically_slower_than_peers() {
    let db = mini_codebase_db();
    let checks: [(&str, ProjectCheck); 9] = [
        ("hotspots", |c, l| project::hotspots(c, l, false, None)),
        ("coupling", |c, l| project::top_coupling(c, l, false, None)),
        ("stale_types", |c, l| {
            project::stale_types(c, l, false, None)
        }),
        ("cycles", |c, l| project::cycles(c, l, false, None)),
        ("bottlenecks", |c, l| {
            project::bottlenecks(c, l, false, None)
        }),
        ("dead_exports", |c, l| {
            project::dead_exports(c, l, false, None)
        }),
        ("unreferenced", |c, l| {
            project::unreferenced_symbols(c, l, false, None)
        }),
        ("same_file", |c, l| {
            project::same_file_only(c, l, false, None)
        }),
        ("test_only", |c, l| {
            project::symbols_test_only_consumers(c, l, false, None)
        }),
    ];

    let mut timings = Vec::new();
    for (name, check) in checks {
        let elapsed = median_elapsed(
            || {
                let _ = check(&db, 20);
            },
            5,
            2,
        );
        timings.push((name.to_string(), elapsed));
    }

    let baseline: Vec<f64> = BASELINE_CHECKS
        .iter()
        .filter_map(|key| timings.iter().find(|(k, _)| k == *key).map(|(_, v)| *v))
        .collect();
    let peer = {
        let mut sorted = baseline.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        sorted[sorted.len() / 2]
    };

    let slow = outliers_vs_median(&timings, CHECK_RATIO);
    let baseline_slow: Vec<_> = slow
        .into_iter()
        .filter(|(name, _)| !BASELINE_CHECKS.contains(&name.as_str()))
        .collect();

    assert!(
        baseline_slow.is_empty(),
        "Analyze check(s) >{CHECK_RATIO:.0}x mini-DB peer median: {} (peer median {:.2}ms)",
        baseline_slow
            .iter()
            .map(|(k, v)| format!("{k}={:.2}ms", v * 1000.0))
            .collect::<Vec<_>>()
            .join(", "),
        peer * 1000.0
    );
}
