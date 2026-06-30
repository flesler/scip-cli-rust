//! Timing helpers for coarse perf regression guards.
#![allow(dead_code)]

const DEFAULT_RUNS: usize = 3;
const DEFAULT_WARMUP: usize = 1;
const MIN_REPORT_MS: f64 = 5.0;

pub fn median_elapsed(mut run: impl FnMut(), runs: usize, warmup: usize) -> f64 {
    for _ in 0..warmup {
        run();
    }
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let start = std::time::Instant::now();
        run();
        samples.push(start.elapsed().as_secs_f64());
    }
    let mut sorted = samples;
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    sorted[sorted.len() / 2]
}

pub fn median_elapsed_default(run: impl FnMut()) -> f64 {
    median_elapsed(run, DEFAULT_RUNS, DEFAULT_WARMUP)
}

pub fn outliers_vs_median(timings: &[(String, f64)], ratio: f64) -> Vec<(String, f64)> {
    if timings.is_empty() {
        return vec![];
    }
    let mut values: Vec<f64> = timings.iter().map(|(_, v)| *v).collect();
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let peer = values[values.len() / 2];
    let floor_s = MIN_REPORT_MS / 1000.0;
    let threshold = (peer * ratio).max(floor_s);
    timings
        .iter()
        .filter(|(_, elapsed)| *elapsed > threshold)
        .map(|(k, v)| (k.clone(), *v))
        .collect()
}
