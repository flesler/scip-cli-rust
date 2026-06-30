//! Shared test harness: indexed typescript-project fixture.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use rusqlite::Connection;
use scip_cli::sql;
use tempfile::TempDir;

static FIXTURE: OnceLock<Option<IndexedFixture>> = OnceLock::new();
static SKIP: OnceLock<Option<String>> = OnceLock::new();

pub struct IndexedFixture {
    pub root: PathBuf,
    pub db_path: PathBuf,
    _guard: TempDir,
    _home: TempDir,
}

fn copy_dir(src: &PathBuf, dst: &PathBuf) -> std::io::Result<()> {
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

fn rust_bin() -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = root.join("target/debug/scip-cli");
    if !bin.exists() {
        let status = Command::new("cargo")
            .arg("build")
            .status()
            .expect("cargo build failed");
        assert!(status.success());
    }
    bin
}

fn build_indexed_fixture() -> Result<IndexedFixture, String> {
    if Command::new("npx").arg("--version").output().is_err() {
        return Err("npx not found (Node.js required for fixture indexing)".into());
    }

    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = repo.join("tests/fixtures/typescript-project");
    if !source.exists() {
        return Err("fixtures missing — run scripts/sync-upstream.sh --apply".into());
    }

    let guard = tempfile::tempdir().map_err(|e| e.to_string())?;
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = guard.path().join("fixture");
    copy_dir(&source, &root).map_err(|e| e.to_string())?;

    let output = Command::new(rust_bin())
        .arg("reindex")
        .current_dir(&root)
        .env("HOME", home.path())
        .output()
        .map_err(|e| e.to_string())?;

    if !output.status.success() {
        return Err(format!(
            "reindex failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let slug = scip_cli::cache::project_cache_slug(&root.canonicalize().unwrap_or(root.clone()));
    let db_path = home
        .path()
        .join(".cache/scip-cli/projects")
        .join(slug)
        .join("index.db");

    if !db_path.is_file() {
        return Err(format!("index.db missing at {}", db_path.display()));
    }

    Ok(IndexedFixture {
        root,
        db_path,
        _guard: guard,
        _home: home,
    })
}

pub fn indexed_fixture() -> Option<&'static IndexedFixture> {
    if FIXTURE.get().is_none() {
        match build_indexed_fixture() {
            Ok(fixture) => {
                let _ = SKIP.set(None);
                let _ = FIXTURE.set(Some(fixture));
            }
            Err(reason) => {
                let _ = SKIP.set(Some(reason));
                let _ = FIXTURE.set(None);
            }
        }
    }
    FIXTURE.get().and_then(|f| f.as_ref())
}

pub fn skip_reason() -> Option<&'static str> {
    let _ = indexed_fixture();
    SKIP.get().and_then(|s| s.as_deref())
}

pub fn require_indexed_fixture() -> Option<&'static IndexedFixture> {
    if let Some(reason) = skip_reason() {
        eprintln!("SKIP: {reason}");
        return None;
    }
    indexed_fixture()
}

pub fn open_index_db(fixture: &IndexedFixture) -> Connection {
    let conn = Connection::open(&fixture.db_path).expect("open index.db");
    sql::configure_read_connection(&conn);
    conn
}

pub fn run_cli(fixture: &IndexedFixture, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(rust_bin())
        .args(args)
        .current_dir(&fixture.root)
        .env("HOME", fixture._home.path())
        .output()
        .expect("run scip-cli");

    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}
