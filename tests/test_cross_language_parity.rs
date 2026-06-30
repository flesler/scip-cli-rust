//! Cross-language parity tests: compare Python vs Rust scip-cli output
//!
//! Mirrors the Go migration's approach (internal/cross/cross_test.go):
//! - Uses synced fixtures from upstream Python repo (via scripts/sync-upstream.sh)
//! - Compares stdout/stderr/exit codes between Python and Rust CLIs

use std::path::PathBuf;
use std::process::Command;
use std::sync::Once;

static INIT: Once = Once::new();
static mut RUST_BIN: Option<PathBuf> = None;
static mut FIXTURE: Option<PathBuf> = None;

fn init() {
    unsafe {
        INIT.call_once(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

            let bin = root.join("target/debug/scip-cli");
            if !bin.exists() {
                let s = Command::new("cargo")
                    .arg("build")
                    .status()
                    .expect("cargo build failed");
                assert!(s.success(), "cargo build returned non-zero");
            }
            RUST_BIN = Some(bin);

            let fix = root.join("tests/fixtures/typescript-project");
            if !fix.exists() {
                panic!(
                    "Fixtures not found at {:?}. Run: scripts/sync-upstream.sh --apply",
                    fix
                );
            }
            FIXTURE = Some(fix);
        });
    }
}

fn rust_bin() -> &'static PathBuf {
    init();
    unsafe { RUST_BIN.as_ref().unwrap() }
}

fn fixture() -> &'static PathBuf {
    init();
    unsafe { FIXTURE.as_ref().unwrap() }
}

struct CmdResult {
    stdout: String,
    stderr: String,
    code: i32,
}

fn run(bin: &PathBuf, args: &[&str]) -> CmdResult {
    let output = Command::new(bin)
        .args(args)
        .current_dir(fixture())
        .output()
        .expect("Failed to execute command");

    CmdResult {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        code: output.status.code().unwrap_or(-1),
    }
}

fn normalize(s: &str) -> String {
    s.lines()
        .map(|l| l.trim_end())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_stderr(s: &str) -> String {
    s.lines()
        .filter(|l| !l.contains("ms)") && !l.contains("Indexed"))
        .map(|l| l.trim_end())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

struct Case {
    name: &'static str,
    args: Vec<&'static str>,
    compare_stdout: bool,
    compare_stderr: bool,
    want_nonzero: bool,
}

impl Case {
    fn new(name: &'static str, args: Vec<&'static str>) -> Self {
        Self {
            name,
            args,
            compare_stdout: true,
            compare_stderr: false,
            want_nonzero: false,
        }
    }

    fn stderr(mut self) -> Self {
        self.compare_stderr = true;
        self
    }
    fn nonzero(mut self) -> Self {
        self.want_nonzero = true;
        self
    }
}

fn compare(c: &Case) {
    let py = run(&PathBuf::from("scip-cli"), &c.args);
    let rs = run(rust_bin(), &c.args);

    if c.want_nonzero {
        assert!(
            py.code != 0 && rs.code != 0,
            "{}: expected non-zero exit (py={}, rs={})",
            c.name,
            py.code,
            rs.code
        );
        return;
    }

    assert_eq!(
        py.code, 0,
        "{}: Python exit {} stderr={}",
        c.name, py.code, py.stderr
    );
    assert_eq!(
        rs.code, 0,
        "{}: Rust exit {} stderr={}",
        c.name, rs.code, rs.stderr
    );

    if c.compare_stdout {
        assert_eq!(
            normalize(&py.stdout),
            normalize(&rs.stdout),
            "{}: stdout mismatch\n--- Python ---\n{}\n--- Rust ---\n{}",
            c.name,
            py.stdout,
            rs.stdout
        );
    }

    if c.compare_stderr {
        assert_eq!(
            normalize_stderr(&py.stderr),
            normalize_stderr(&rs.stderr),
            "{}: stderr mismatch\n--- Python ---\n{}\n--- Rust ---\n{}",
            c.name,
            py.stderr,
            rs.stderr
        );
    }
}

fn parity_cases() -> Vec<Case> {
    vec![
        Case::new("search_greet", vec!["search", "greet", "--limit", "3"]),
        Case::new(
            "search_qualified_field",
            vec!["search", "Options.verbose", "--limit", "3"],
        ),
        Case::new(
            "search_multi_pattern",
            vec!["search", "run", "greet", "--limit", "5"],
        ),
        Case::new(
            "search_paths_only",
            vec!["search", "greet", "--paths-only", "--limit", "3"],
        ),
        Case::new(
            "search_kind_class",
            vec!["search", "Widget", "--kind", "class", "--limit", "5"],
        ),
        Case::new(
            "search_names_only",
            vec!["search", "greet", "--names-only", "--limit", "3"],
        ),
        Case::new(
            "symbols_by_path",
            vec!["symbols", "src/helper.ts", "--limit", "10"],
        ),
        Case::new(
            "symbols_bare_filename",
            vec!["symbols", "helper.ts", "--limit", "10"],
        ),
        Case::new("code_single", vec!["code", "greet", "--limit", "1"]),
        Case::new(
            "code_multi_snippet",
            vec!["code", "greet", "run", "--snippet", "--limit", "1"],
        ),
        Case::new(
            "code_ambiguous_handler",
            vec!["code", "Handler", "--snippet", "--limit", "2"],
        ),
        Case::new(
            "code_qualified_field",
            vec!["code", "Options.verbose", "--snippet", "--limit", "1"],
        ),
        Case::new(
            "code_line_numbers",
            vec!["code", "greet", "--limit", "1", "-n"],
        ),
        Case::new(
            "code_full",
            vec!["code", "Widget", "--full", "--limit", "1"],
        ),
        Case::new(
            "refs_paths_only",
            vec!["refs", "greet", "--paths-only", "--limit", "10"],
        ),
        Case::new("refs_multi", vec!["refs", "greet", "run", "--limit", "10"]),
        Case::new(
            "refs_multi_paths_only",
            vec!["refs", "greet", "run", "--paths-only", "--limit", "10"],
        ),
        Case::new(
            "refs_ambiguous_stderr",
            vec!["refs", "Opts", "--limit", "5"],
        )
        .stderr(),
        Case::new("members_widget", vec!["members", "Widget", "--names-only"]),
        Case::new(
            "members_options",
            vec!["members", "Options", "--names-only"],
        ),
        Case::new(
            "rdeps_helper",
            vec!["rdeps", "src/helper.ts", "--limit", "10"],
        ),
        Case::new("deps_symbol", vec!["deps", "useWidget", "--limit", "10"]),
        Case::new("deps_short_symbol", vec!["deps", "io", "--limit", "5"]),
        Case::new("deps_file", vec!["deps", "src/user.ts", "--limit", "10"]),
        Case::new(
            "deps_paths_only",
            vec!["deps", "src/user.ts", "--paths-only", "--limit", "10"],
        ),
        Case::new("analyze_project", vec!["analyze", "--limit", "5"]),
        Case::new(
            "analyze_priority_high",
            vec!["analyze", "--priority", "high", "--limit", "15"],
        ),
        Case::new(
            "analyze_file",
            vec!["analyze", "src/helper.ts", "--limit", "10"],
        ),
        Case::new("analyze_symbol", vec!["analyze", "Widget", "--limit", "10"]),
        Case::new("analyze_directory", vec!["analyze", "src", "--limit", "10"]),
    ]
}

#[test]
fn test_version() {
    let py = run(&PathBuf::from("scip-cli"), &["--version"]);
    let rs = run(rust_bin(), &["--version"]);
    assert_eq!(py.code, 0);
    assert_eq!(rs.code, 0);
    assert!(
        py.stdout.contains("scip-cli"),
        "Python version: {}",
        py.stdout
    );
    assert!(
        rs.stdout.contains("scip-cli"),
        "Rust version: {}",
        rs.stdout
    );
}

#[test]
fn test_skill() {
    // Rust SKILL.md is intentionally adapted (sed overlay), so we only
    // verify both CLIs can produce output, not that they match exactly.
    let py = run(&PathBuf::from("scip-cli"), &["skill"]);
    let rs = run(rust_bin(), &["skill"]);
    assert_eq!(
        py.code, 0,
        "Python skill exit {} stderr={}",
        py.code, py.stderr
    );
    assert_eq!(
        rs.code, 0,
        "Rust skill exit {} stderr={}",
        rs.code, rs.stderr
    );
    assert!(!py.stdout.is_empty(), "Python skill produced no output");
    assert!(!rs.stdout.is_empty(), "Rust skill produced no output");
}

#[test]
fn test_all_parity_cases() {
    for c in parity_cases() {
        compare(&c);
    }
}

#[test]
fn test_search_paths_pipe_symbols() {
    let py = run(
        &PathBuf::from("scip-cli"),
        &["search", "greet", "--paths-only", "--limit", "3"],
    );
    let rs = run(
        rust_bin(),
        &["search", "greet", "--paths-only", "--limit", "3"],
    );
    assert_eq!(py.code, 0);
    assert_eq!(rs.code, 0);
    assert_eq!(
        normalize(&py.stdout),
        normalize(&rs.stdout),
        "search paths mismatch"
    );

    let first = normalize(&py.stdout)
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_string();
    let args = vec!["symbols", first.as_str(), "--limit", "10"];
    let py2 = run(&PathBuf::from("scip-cli"), &args);
    let rs2 = run(rust_bin(), &args);
    assert_eq!(
        normalize(&py2.stdout),
        normalize(&rs2.stdout),
        "symbols from search path mismatch"
    );
}

#[test]
fn test_code_partial_miss() {
    let args = &[
        "code",
        "greet",
        "__scip_cli_missing_xyz__",
        "--snippet",
        "--limit",
        "1",
    ];
    let py = run(&PathBuf::from("scip-cli"), args);
    let rs = run(rust_bin(), args);
    assert_eq!(py.code, 0, "Python partial miss should succeed");
    assert_eq!(rs.code, 0, "Rust partial miss should succeed");
    assert_eq!(
        normalize(&py.stdout),
        normalize(&rs.stdout),
        "partial miss stdout mismatch"
    );

    let py_err = py.stderr.to_lowercase();
    let rs_err = rs.stderr.to_lowercase();
    assert!(
        py_err.contains("not found") || py_err.contains("missing"),
        "Python stderr: {}",
        py.stderr
    );
    assert!(
        rs_err.contains("not found") || rs_err.contains("missing"),
        "Rust stderr: {}",
        rs.stderr
    );
}

#[test]
fn test_missing_symbol_exit() {
    compare(&Case::new("code_missing", vec!["code", "__scip_cli_missing_xyz__"]).nonzero());
}

#[test]
fn test_invalid_kind_exit() {
    compare(
        &Case::new(
            "search_invalid_kind",
            vec!["search", "greet", "--kind", "bogus"],
        )
        .nonzero(),
    );
}

#[test]
fn test_invalid_priority_exit() {
    compare(
        &Case::new(
            "analyze_invalid_priority",
            vec!["analyze", "--priority", "bogus", "--limit", "5"],
        )
        .nonzero(),
    );
}

#[test]
fn test_analyze_rejects_path_scope() {
    compare(
        &Case::new(
            "analyze_rejects_path",
            vec!["analyze", "--path", "src", "--limit", "5"],
        )
        .nonzero(),
    );
}
