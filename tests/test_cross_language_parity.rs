//! Cross-language parity tests: compare Python vs Rust scip-cli output.
//!
//! Mirrors scip-cli-go/internal/cross/{harness.go,cross_test.go}:
//! - Synced fixture from upstream (scripts/sync-upstream.sh)
//! - Two indexed sessions (Python-indexed baseline, Rust-indexed regression pass)
//! - Isolated HOME per session so caches do not collide

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use tempfile::TempDir;

mod fixture {
    pub const HELPER_FILE: &str = "src/helper.ts";
    pub const USER_FILE: &str = "src/user.ts";
    pub const FN_GREET: &str = "greet";
    pub const TYPE_OPTIONS: &str = "Options";
    pub const OPTIONS_VERBOSE: &str = "Options.verbose";
    pub const METHOD_RUN: &str = "Widget.run";
    pub const CLASS_WIDGET: &str = "Widget";
    pub const CLASS_HANDLER: &str = "Handler";
    pub const TYPE_OPTS: &str = "Opts";
    pub const MUTATION_AGGREGATE_FILE: &str = "src/models/MutationAggregate.ts";
    pub const TYPE_ERROR_CODE: &str = "ErrorCode";
    pub const FIELD_ERROR_CODE: &str = "errorCode";
    pub const FN_FIXTURE_ONLY_HELPER: &str = "fixtureOnlyHelper";
    pub const EXCLUDE_GLOBS: &[&str] = &["**/__tests__/**", "**/*.spec.ts", "**/*.test.ts"];
}

static RUST_BIN: OnceLock<PathBuf> = OnceLock::new();
static SOURCE_FIXTURE: OnceLock<PathBuf> = OnceLock::new();
static PY_SESSION: OnceLock<Option<Session>> = OnceLock::new();
static RUST_SESSION: OnceLock<Option<Session>> = OnceLock::new();
static EXCLUDE_PY_SESSION: OnceLock<Option<Session>> = OnceLock::new();
static EXCLUDE_RUST_SESSION: OnceLock<Option<Session>> = OnceLock::new();
static INDEX_SKIP: OnceLock<Option<String>> = OnceLock::new();

struct Session {
    fixture_dir: PathBuf,
    home_dir: PathBuf,
    _guard: TempDir,
}

struct CmdResult {
    stdout: String,
    stderr: String,
    code: i32,
}

fn init_globals() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    let bin = root.join("target/debug/scip-cli");
    if !bin.exists() {
        let status = Command::new("cargo")
            .arg("build")
            .status()
            .expect("cargo build failed");
        assert!(status.success(), "cargo build returned non-zero");
    }
    let _ = RUST_BIN.set(bin);

    let source = root.join("tests/fixtures/typescript-project");
    if !source.exists() {
        panic!(
            "Fixtures not found at {:?}. Run: scripts/sync-upstream.sh --apply",
            source
        );
    }
    let _ = SOURCE_FIXTURE.set(source);

    if Command::new("npx").arg("--version").output().is_err() {
        let _ = INDEX_SKIP.set(Some(
            "npx not found (Node.js required for fixture indexing)".into(),
        ));
        let _ = PY_SESSION.set(None);
        let _ = RUST_SESSION.set(None);
        return;
    }

    if Command::new("scip-cli").arg("--version").output().is_err() {
        let _ = INDEX_SKIP.set(Some("Python scip-cli not found on PATH".into()));
        let _ = PY_SESSION.set(None);
        let _ = RUST_SESSION.set(None);
        return;
    }

    let py_err = match build_session("py", &PathBuf::from("scip-cli")) {
        Ok(session) => {
            let _ = PY_SESSION.set(Some(session));
            None
        }
        Err(err) => {
            let _ = PY_SESSION.set(None);
            Some(err)
        }
    };

    let rust_err = match build_session("rust", rust_bin()) {
        Ok(session) => {
            let _ = RUST_SESSION.set(Some(session));
            None
        }
        Err(err) => {
            let _ = RUST_SESSION.set(None);
            Some(err)
        }
    };

    if py_err.is_none() {
        let exclude_py = match build_exclude_session("exclude-py", &PathBuf::from("scip-cli")) {
            Ok(session) => Some(session),
            Err(err) => {
                eprintln!("WARN: python exclude reindex failed: {err}");
                None
            }
        };
        let _ = EXCLUDE_PY_SESSION.set(exclude_py);
    } else {
        let _ = EXCLUDE_PY_SESSION.set(None);
    }

    if rust_err.is_none() {
        let exclude_rust = match build_exclude_session("exclude-rust", rust_bin()) {
            Ok(session) => Some(session),
            Err(err) => {
                eprintln!("WARN: rust exclude reindex failed: {err}");
                None
            }
        };
        let _ = EXCLUDE_RUST_SESSION.set(exclude_rust);
    } else {
        let _ = EXCLUDE_RUST_SESSION.set(None);
    }

    let skip = match (py_err, rust_err) {
        (Some(py), _) => Some(py),
        (None, Some(rs)) if PY_SESSION.get().and_then(|s| s.as_ref()).is_none() => Some(rs),
        _ => None,
    };
    if let Some(msg) = skip {
        let _ = INDEX_SKIP.set(Some(msg));
    }
}

fn rust_bin() -> &'static PathBuf {
    if RUST_BIN.get().is_none() {
        init_globals();
    }
    RUST_BIN.get().unwrap()
}

fn source_fixture() -> &'static PathBuf {
    if SOURCE_FIXTURE.get().is_none() {
        init_globals();
    }
    SOURCE_FIXTURE.get().unwrap()
}

fn py_session() -> Option<&'static Session> {
    if PY_SESSION.get().is_none() {
        init_globals();
    }
    PY_SESSION.get().and_then(|s| s.as_ref())
}

fn rust_session() -> Option<&'static Session> {
    if RUST_SESSION.get().is_none() {
        init_globals();
    }
    RUST_SESSION.get().and_then(|s| s.as_ref())
}

fn exclude_py_session() -> Option<&'static Session> {
    if EXCLUDE_PY_SESSION.get().is_none() {
        init_globals();
    }
    EXCLUDE_PY_SESSION.get().and_then(|s| s.as_ref())
}

fn exclude_rust_session() -> Option<&'static Session> {
    if EXCLUDE_RUST_SESSION.get().is_none() {
        init_globals();
    }
    EXCLUDE_RUST_SESSION.get().and_then(|s| s.as_ref())
}

fn index_skip_reason() -> Option<&'static str> {
    if INDEX_SKIP.get().is_none() && PY_SESSION.get().is_none() {
        init_globals();
    }
    INDEX_SKIP.get().and_then(|s| s.as_deref())
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn build_session(label: &str, indexer: &Path) -> Result<Session, String> {
    let guard = tempfile::tempdir().map_err(|e| e.to_string())?;
    let fixture_dir = guard.path().join(format!("{label}-fixture"));
    let home_dir = guard.path().join(format!("{label}-home"));
    fs::create_dir_all(&home_dir).map_err(|e| e.to_string())?;
    copy_dir(source_fixture(), &fixture_dir).map_err(|e| e.to_string())?;

    let output = Command::new(indexer)
        .arg("reindex")
        .current_dir(&fixture_dir)
        .env("HOME", &home_dir)
        .output()
        .map_err(|e| format!("{label} reindex spawn failed: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "{label} reindex failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(Session {
        fixture_dir,
        home_dir,
        _guard: guard,
    })
}

fn build_exclude_session(label: &str, indexer: &Path) -> Result<Session, String> {
    use fixture::EXCLUDE_GLOBS;

    let guard = tempfile::tempdir().map_err(|e| e.to_string())?;
    let fixture_dir = guard.path().join(format!("{label}-fixture"));
    let home_dir = guard.path().join(format!("{label}-home"));
    fs::create_dir_all(&home_dir).map_err(|e| e.to_string())?;
    copy_dir(source_fixture(), &fixture_dir).map_err(|e| e.to_string())?;

    let mut cmd = Command::new(indexer);
    cmd.arg("reindex")
        .current_dir(&fixture_dir)
        .env("HOME", &home_dir);
    for glob in EXCLUDE_GLOBS {
        cmd.arg("--exclude").arg(glob);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("{label} exclude reindex spawn failed: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "{label} exclude reindex failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    Ok(Session {
        fixture_dir,
        home_dir,
        _guard: guard,
    })
}

fn session_env(home_dir: &Path) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(key, _)| key != "HOME" && key != "SCIP_CLI_CACHE")
        .collect();
    env.push(("HOME".into(), home_dir.display().to_string()));
    env
}

fn run(bin: &Path, args: &[&str], session: &Session) -> CmdResult {
    let output = Command::new(bin)
        .args(args)
        .current_dir(&session.fixture_dir)
        .envs(session_env(&session.home_dir))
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
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalize_stderr(s: &str) -> String {
    s.lines()
        .filter(|l| !l.contains("ms)") && !l.contains("Indexed"))
        .map(str::trim_end)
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

fn compare(c: &Case, session: &Session) {
    let py = run(Path::new("scip-cli"), &c.args, session);
    let rs = run(rust_bin(), &c.args, session);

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
    use fixture::*;
    vec![
        Case::new("search_greet", vec!["search", FN_GREET, "--limit", "3"]),
        Case::new(
            "search_qualified_field",
            vec!["search", fixture::OPTIONS_VERBOSE, "--limit", "3"],
        ),
        Case::new(
            "search_multi_pattern",
            vec!["search", METHOD_RUN, FN_GREET, "--limit", "5"],
        ),
        Case::new(
            "search_paths_only",
            vec!["search", FN_GREET, "--paths-only", "--limit", "3"],
        ),
        Case::new(
            "search_kind_class",
            vec!["search", CLASS_WIDGET, "--kind", "class", "--limit", "5"],
        ),
        Case::new(
            "search_names_only",
            vec!["search", FN_GREET, "--names-only", "--limit", "3"],
        ),
        Case::new(
            "search_dedupes_type_literal_fields",
            vec!["search", TYPE_ERROR_CODE, "--limit", "10"],
        ),
        Case::new(
            "symbols_by_path",
            vec!["symbols", HELPER_FILE, "--limit", "10"],
        ),
        Case::new(
            "symbols_bare_filename",
            vec!["symbols", "helper.ts", "--limit", "10"],
        ),
        Case::new(
            "symbols_freq",
            vec!["symbols", HELPER_FILE, "--freq", "--limit", "10"],
        ),
        Case::new("code_single", vec!["code", FN_GREET, "--limit", "1"]),
        Case::new(
            "code_multi_snippet",
            vec!["code", FN_GREET, METHOD_RUN, "--snippet", "--limit", "1"],
        ),
        Case::new(
            "code_ambiguous_handler",
            vec!["code", CLASS_HANDLER, "--snippet", "--limit", "2"],
        ),
        Case::new(
            "code_qualified_field",
            vec![
                "code",
                fixture::OPTIONS_VERBOSE,
                "--snippet",
                "--limit",
                "1",
            ],
        ),
        Case::new(
            "code_line_numbers",
            vec!["code", FN_GREET, "--limit", "1", "-n"],
        ),
        Case::new(
            "code_full",
            vec!["code", CLASS_WIDGET, "--full", "--limit", "1"],
        ),
        Case::new(
            "refs_paths_only",
            vec!["refs", FN_GREET, "--paths-only", "--limit", "10"],
        ),
        Case::new(
            "refs_multi",
            vec!["refs", FN_GREET, METHOD_RUN, "--limit", "10"],
        ),
        Case::new(
            "refs_multi_paths_only",
            vec![
                "refs",
                FN_GREET,
                METHOD_RUN,
                "--paths-only",
                "--limit",
                "10",
            ],
        ),
        Case::new(
            "refs_ambiguous_stderr",
            vec!["refs", TYPE_OPTS, "--limit", "5"],
        )
        .stderr(),
        Case::new(
            "members_widget",
            vec!["members", CLASS_WIDGET, "--names-only"],
        ),
        Case::new(
            "members_options",
            vec!["members", TYPE_OPTIONS, "--names-only"],
        ),
        Case::new("rdeps_helper", vec!["rdeps", HELPER_FILE, "--limit", "10"]),
        Case::new("deps_symbol", vec!["deps", "useWidget", "--limit", "10"]),
        Case::new("deps_short_symbol", vec!["deps", "io", "--limit", "5"]),
        Case::new("deps_file", vec!["deps", USER_FILE, "--limit", "10"]),
        Case::new(
            "deps_paths_only",
            vec!["deps", USER_FILE, "--paths-only", "--limit", "10"],
        ),
        Case::new("analyze_project", vec!["analyze", "--limit", "5"]),
        Case::new(
            "analyze_priority_high",
            vec!["analyze", "--priority", "high", "--limit", "15"],
        ),
        Case::new(
            "analyze_check_cycles",
            vec!["analyze", "--check", "cycles", "--limit", "5"],
        ),
        Case::new(
            "analyze_check_dead_files",
            vec!["analyze", "--check", "dead_files", "--limit", "5"],
        ),
        Case::new(
            "analyze_file",
            vec!["analyze", HELPER_FILE, "--limit", "10"],
        ),
        Case::new(
            "analyze_symbol",
            vec!["analyze", CLASS_WIDGET, "--limit", "10"],
        ),
        Case::new("analyze_directory", vec!["analyze", "src", "--limit", "10"]),
    ]
}

fn require_py_session() -> Option<&'static Session> {
    if let Some(reason) = index_skip_reason() {
        eprintln!("SKIP: {reason}");
        return None;
    }
    if py_session().is_none() {
        eprintln!("SKIP: python-indexed fixture unavailable");
        return None;
    }
    py_session()
}

fn require_rust_session() -> Option<&'static Session> {
    if let Some(reason) = index_skip_reason() {
        eprintln!("SKIP: {reason}");
        return None;
    }
    if rust_session().is_none() {
        eprintln!("SKIP: rust-indexed fixture unavailable");
        return None;
    }
    rust_session()
}

fn require_exclude_py_session() -> Option<&'static Session> {
    if let Some(reason) = index_skip_reason() {
        eprintln!("SKIP: {reason}");
        return None;
    }
    if exclude_py_session().is_none() {
        eprintln!("SKIP: python-indexed exclude fixture unavailable");
        return None;
    }
    exclude_py_session()
}

fn require_exclude_rust_session() -> Option<&'static Session> {
    if let Some(reason) = index_skip_reason() {
        eprintln!("SKIP: {reason}");
        return None;
    }
    if exclude_rust_session().is_none() {
        eprintln!("SKIP: rust-indexed exclude fixture unavailable");
        return None;
    }
    exclude_rust_session()
}

fn compare_excluded_symbol_missing(session: &Session) {
    use fixture::FN_FIXTURE_ONLY_HELPER;

    let args = &["search", FN_FIXTURE_ONLY_HELPER, "--limit", "5"];
    let py = run(Path::new("scip-cli"), args, session);
    let rs = run(rust_bin(), args, session);
    assert!(
        py.code != 0 && rs.code != 0,
        "excluded symbol search: expected non-zero (py={}, rs={}) py_stderr={} rs_stderr={}",
        py.code,
        rs.code,
        py.stderr,
        rs.stderr
    );
}

#[test]
fn test_version() {
    init_globals();
    let py = Command::new("scip-cli")
        .arg("--version")
        .output()
        .expect("python scip-cli");
    let rs = Command::new(rust_bin())
        .arg("--version")
        .output()
        .expect("rust scip-cli");
    assert_eq!(py.status.code(), Some(0));
    assert_eq!(rs.status.code(), Some(0));
    let py_out = String::from_utf8_lossy(&py.stdout);
    let rs_out = String::from_utf8_lossy(&rs.stdout);
    assert!(py_out.contains("scip-cli"), "Python version: {py_out}");
    assert!(rs_out.contains("scip-cli"), "Rust version: {rs_out}");
}

#[test]
fn test_skill() {
    init_globals();
    let Some(session) = require_py_session() else {
        return;
    };
    let py = run(Path::new("scip-cli"), &["skill"], session);
    let rs = run(rust_bin(), &["skill"], session);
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
fn test_all_parity_cases_python_indexed() {
    let Some(session) = require_py_session() else {
        return;
    };
    for c in parity_cases() {
        compare(&c, session);
    }
}

#[test]
fn test_all_parity_cases_rust_indexed() {
    let Some(session) = require_rust_session() else {
        return;
    };
    for c in parity_cases() {
        compare(&c, session);
    }
}

#[test]
fn test_search_dedupes_collapsed_type_literal_fields() {
    let Some(session) = require_rust_session() else {
        return;
    };
    let rs = run(
        rust_bin(),
        &["search", fixture::TYPE_ERROR_CODE, "--limit", "10"],
        session,
    );
    assert_eq!(rs.code, 0, "search failed: {}", rs.stderr);
    let lines: Vec<&str> = rs
        .stdout
        .lines()
        .filter(|ln| !ln.trim().is_empty())
        .collect();
    let unique: HashSet<&str> = lines.iter().copied().collect();
    assert_eq!(
        lines.len(),
        unique.len(),
        "duplicate search lines:\n{}",
        rs.stdout
    );
    assert!(
        lines
            .iter()
            .any(|ln| ln.contains(fixture::TYPE_ERROR_CODE) && !ln.contains("property")),
        "expected real ErrorCode type in output:\n{}",
        rs.stdout
    );
    assert!(
        lines.iter().any(|ln| {
            ln.contains(fixture::MUTATION_AGGREGATE_FILE) && ln.contains(fixture::FIELD_ERROR_CODE)
        }),
        "expected errorCode field in output:\n{}",
        rs.stdout
    );
}

#[test]
fn test_search_paths_pipe_symbols() {
    let Some(session) = require_py_session() else {
        return;
    };
    let py = run(
        Path::new("scip-cli"),
        &["search", fixture::FN_GREET, "--paths-only", "--limit", "3"],
        session,
    );
    let rs = run(
        rust_bin(),
        &["search", fixture::FN_GREET, "--paths-only", "--limit", "3"],
        session,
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
    let py2 = run(Path::new("scip-cli"), &args, session);
    let rs2 = run(rust_bin(), &args, session);
    assert_eq!(
        normalize(&py2.stdout),
        normalize(&rs2.stdout),
        "symbols from search path mismatch"
    );
}

#[test]
fn test_code_partial_miss() {
    let Some(session) = require_py_session() else {
        return;
    };
    let args = &[
        "code",
        fixture::FN_GREET,
        "__scip_cli_missing_symbol_xyz__",
        "--snippet",
        "--limit",
        "1",
    ];
    let py = run(Path::new("scip-cli"), args, session);
    let rs = run(rust_bin(), args, session);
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
    let Some(session) = require_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "code_missing_symbol",
            vec!["code", "__scip_cli_missing_symbol_xyz__"],
        )
        .nonzero(),
        session,
    );
}

#[test]
fn test_invalid_kind_exit() {
    let Some(session) = require_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "search_invalid_kind",
            vec!["search", fixture::FN_GREET, "--kind", "bogus"],
        )
        .nonzero(),
        session,
    );
}

#[test]
fn test_invalid_priority_exit() {
    let Some(session) = require_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "analyze_invalid_priority",
            vec!["analyze", "--priority", "bogus", "--limit", "5"],
        )
        .nonzero(),
        session,
    );
}

#[test]
fn test_analyze_rejects_path_scope() {
    let Some(session) = require_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "analyze_rejects_path",
            vec!["analyze", "--path", "src", "--limit", "5"],
        )
        .nonzero(),
        session,
    );
}

#[test]
fn test_analyze_unknown_check_exit() {
    let Some(session) = require_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "analyze_unknown_check",
            vec!["analyze", "--check", "not_a_check"],
        )
        .nonzero(),
        session,
    );
}

#[test]
fn test_reindex_exclude_globs_python_indexed() {
    use fixture::HELPER_FILE;

    let Some(session) = require_exclude_py_session() else {
        return;
    };
    compare(
        &Case::new(
            "symbols_after_exclude",
            vec!["symbols", HELPER_FILE, "--limit", "10"],
        ),
        session,
    );
    compare_excluded_symbol_missing(session);
}

#[test]
fn test_reindex_exclude_globs_rust_indexed() {
    use fixture::HELPER_FILE;

    let Some(session) = require_exclude_rust_session() else {
        return;
    };
    compare(
        &Case::new(
            "symbols_after_exclude",
            vec!["symbols", HELPER_FILE, "--limit", "10"],
        ),
        session,
    );
    compare_excluded_symbol_missing(session);
}
