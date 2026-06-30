mod common;
mod fixture_catalog;
mod perf_util;

use common::{require_indexed_fixture, run_cli};
use fixture_catalog::{CLASS_WIDGET, FN_GREET, HELPER_FILE};
use perf_util::{median_elapsed_default, outliers_vs_median};

const FAST_RATIO: f64 = 5.0;
const ANALYZE_FULL_VS_HIGH_RATIO: f64 = 6.0;

fn time_cli(fixture: &common::IndexedFixture, args: &[&str]) -> f64 {
    median_elapsed_default(|| {
        let _ = run_cli(fixture, args);
    })
}

#[test]
fn test_command_timings_no_dramatic_outliers() {
    let Some(fixture) = require_indexed_fixture() else {
        return;
    };

    let fast: Vec<(String, f64)> = vec![
        (
            "search".into(),
            time_cli(fixture, &["search", FN_GREET, "--limit", "3"]),
        ),
        (
            "symbols".into(),
            time_cli(fixture, &["symbols", HELPER_FILE, "--limit", "10"]),
        ),
        (
            "code".into(),
            time_cli(fixture, &["code", FN_GREET, "--limit", "1"]),
        ),
        (
            "refs".into(),
            time_cli(
                fixture,
                &["refs", FN_GREET, "--paths-only", "--limit", "10"],
            ),
        ),
        (
            "members".into(),
            time_cli(fixture, &["members", CLASS_WIDGET, "--names-only"]),
        ),
        (
            "rdeps".into(),
            time_cli(fixture, &["rdeps", HELPER_FILE, "--limit", "10"]),
        ),
        (
            "deps".into(),
            time_cli(fixture, &["deps", FN_GREET, "--limit", "10"]),
        ),
    ];

    let fast_outliers = outliers_vs_median(&fast, FAST_RATIO);
    assert!(
        fast_outliers.is_empty(),
        "Fast commands skewed vs peers on fixture (>{FAST_RATIO:.0}x median): {}",
        fast_outliers
            .iter()
            .map(|(k, v)| format!("{k}={:.1}ms", v * 1000.0))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let fast_peer = {
        let mut vals: Vec<f64> = fast.iter().map(|(_, v)| *v).collect();
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
        vals[vals.len() / 2]
    };

    let analyze_high = time_cli(fixture, &["analyze", "--priority", "high", "--limit", "5"]);
    let analyze_high_limit = (fast_peer * FAST_RATIO).max(analyze_high);
    assert!(
        analyze_high <= analyze_high_limit,
        "analyze --priority high too slow on fixture: {:.1}ms (limit {:.1}ms)",
        analyze_high * 1000.0,
        analyze_high_limit * 1000.0
    );

    let analyze_all = time_cli(fixture, &["analyze", "--limit", "5"]);
    let analyze_all_limit = (analyze_high * ANALYZE_FULL_VS_HIGH_RATIO).max(analyze_high);
    assert!(
        analyze_all <= analyze_all_limit,
        "analyze (all priorities) too slow vs high-only on fixture: {:.1}ms vs high {:.1}ms (limit {:.1}ms)",
        analyze_all * 1000.0,
        analyze_high * 1000.0,
        analyze_all_limit * 1000.0
    );
}
