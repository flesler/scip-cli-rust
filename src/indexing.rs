use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;

use crate::cache;
use crate::config;
use crate::debug;
use crate::discover;
use crate::merge;
use crate::project::Language;
use crate::scip_tool;
use crate::scope;
use crate::symbols;

const _INDEX_TIMEOUT: u64 = 300;
const DEFAULT_MAX_HEAP_MB: u32 = 8192;
const PROGRESS_LOG_MIN_PROJECTS: usize = 10;
const MAX_TS_INDEX_BATCH_SIZE: usize = 2_147_483_647;

static SCIP_VERSION_WARNED: AtomicBool = AtomicBool::new(false);

pub fn default_index_workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8)
}

fn format_db_size(db_path: &Path) -> String {
    let nbytes = fs::metadata(db_path).map(|m| m.len()).unwrap_or(0);
    if nbytes < 1024 {
        format!("{} B", nbytes)
    } else if nbytes < 1024 * 1024 {
        format!("{:.1} KB", nbytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", nbytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn log_index_complete(db_path: &Path, lang: &str, projects: Option<usize>, skipped: usize) {
    let size = format_db_size(db_path);
    let mut suffix = String::new();
    if let Some(p) = projects {
        if p > 1 {
            suffix.push_str(&format!(", {} tsconfigs", p));
            if skipped > 0 {
                suffix.push_str(&format!(", {} skipped", skipped));
            }
        }
    }
    eprintln!(
        "Indexed {} ({}, {}{})",
        db_path.display(),
        size,
        lang,
        suffix
    );
}

fn run_subprocess(cmd: &mut Command) -> anyhow::Result<std::process::Output> {
    let output = cmd.output()?;
    Ok(output)
}

fn parse_heap_mb(value: &str, source: &str) -> anyhow::Result<u32> {
    let parsed: u32 = value.parse().map_err(|_| {
        anyhow::anyhow!(
            "Invalid {}: expected a positive integer, got {:?}",
            source,
            value
        )
    })?;
    if parsed == 0 {
        anyhow::bail!("Invalid {}: expected a positive integer", source);
    }
    Ok(parsed)
}

pub fn indexer_env(project_root: Option<&Path>) -> std::collections::HashMap<String, String> {
    let mut env: std::collections::HashMap<String, String> = std::env::vars().collect();

    let heap_mb = if let Ok(val) = std::env::var("SCIP_CLI_MAX_HEAP_MB") {
        parse_heap_mb(&val, "SCIP_CLI_MAX_HEAP_MB").unwrap_or(DEFAULT_MAX_HEAP_MB) as i64
    } else if let Some(root) = project_root {
        if let Ok(settings) = config::load_project_config(root) {
            settings.max_heap_mb.unwrap_or(DEFAULT_MAX_HEAP_MB as i64)
        } else {
            DEFAULT_MAX_HEAP_MB as i64
        }
    } else {
        DEFAULT_MAX_HEAP_MB as i64
    };

    let flag = format!("--max-old-space-size={}", heap_mb);
    let node_options = env.get("NODE_OPTIONS").cloned().unwrap_or_default();
    if !node_options.contains(&flag) {
        let new_options = if node_options.is_empty() {
            flag
        } else {
            format!("{} {}", node_options, flag)
        };
        env.insert("NODE_OPTIONS".to_string(), new_options);
    }

    env
}

pub fn typescript_projects(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let settings = config::load_project_config(root).ok();
    let scope = scope::load_index_scope(root);

    if let Some(scope) = scope {
        let discovered = discover::discover_typescript_projects(root);
        let filtered = scope::projects_matching_scope(&discovered, &scope.paths);
        if filtered.is_empty() {
            let joined = scope.paths.join(", ");
            anyhow::bail!("No TypeScript projects found under index scope: {}", joined);
        }
        let mut sorted = filtered;
        sorted.sort();
        return Ok(sorted);
    }

    let configured = if let Some(ref s) = settings {
        if !s.index_roots.is_empty() {
            config::resolve_index_roots(root, s)?
        } else {
            vec![]
        }
    } else {
        vec![]
    };

    if let Some(ref s) = settings {
        if s.only_index_roots {
            if configured.is_empty() {
                anyhow::bail!(
                    "onlyIndexRoots is true but no indexRoots are configured in {}",
                    config::CONFIG_FILENAME
                );
            }
            return Ok(configured);
        }
    }

    let discovered = discover::discover_typescript_projects(root);
    let mut merged: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    for path in discovered {
        merged.insert(path.to_string_lossy().to_string(), path);
    }
    for path in configured {
        merged.insert(path.to_string_lossy().to_string(), path);
    }
    let mut result: Vec<PathBuf> = merged.into_values().collect();
    result.sort();
    Ok(result)
}

fn run_indexer_command(
    binary: &str,
    args: &[&str],
    cwd: &Path,
    env: &std::collections::HashMap<String, String>,
) -> (bool, Option<std::process::Output>) {
    match Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .envs(env)
        .output()
    {
        Ok(output) => {
            if output.status.success() {
                (true, Some(output))
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.to_lowercase().contains("not found") {
                    (false, Some(output))
                } else {
                    (true, Some(output))
                }
            }
        }
        Err(_) => (false, None),
    }
}

fn install_via_npx(
    package: &str,
    args: &[&str],
    cwd: &Path,
    env: &std::collections::HashMap<String, String>,
) -> anyhow::Result<std::process::Output> {
    debug::debug_log("Tool not found, trying npx (will download automatically)...");
    let mut cmd = Command::new("npx");
    cmd.arg("-y").arg(package);
    for arg in args {
        cmd.arg(arg);
    }
    cmd.current_dir(cwd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    run_subprocess(&mut cmd)
}

fn install_via_go_install(
    go_package: &str,
    binary: &str,
    args: &[&str],
    cwd: &Path,
    env: &std::collections::HashMap<String, String>,
) -> anyhow::Result<std::process::Output> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    let go_bin_dir = PathBuf::from(&home).join("go").join("bin");
    let go_binary = go_bin_dir.join(binary);

    if go_binary.exists() {
        debug::debug_log(&format!("Found {} at {}", binary, go_binary.display()));
        let mut cmd = Command::new(&go_binary);
        cmd.args(args).current_dir(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        return run_subprocess(&mut cmd);
    }

    let install_spec = format!("{}@latest", go_package);
    debug::debug_log(&format!(
        "Tool not found, installing via go install {}...",
        install_spec
    ));
    let mut install_cmd = Command::new("go");
    install_cmd.arg("install").arg(&install_spec);
    install_cmd.current_dir(cwd);
    for (k, v) in env {
        install_cmd.env(k, v);
    }
    let install_result = run_subprocess(&mut install_cmd)?;
    if !install_result.status.success() {
        let stderr = String::from_utf8_lossy(&install_result.stderr);
        anyhow::bail!("Failed to install {} via go install: {}", binary, stderr);
    }
    debug::debug_log(&format!("{} installed, retrying...", binary));

    let mut cmd = Command::new(&go_binary);
    cmd.args(args).current_dir(cwd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    run_subprocess(&mut cmd)
}

fn install_via_rustup(
    component: &str,
    binary: &str,
    args: &[&str],
    cwd: &Path,
    env: &std::collections::HashMap<String, String>,
) -> anyhow::Result<std::process::Output> {
    debug::debug_log(&format!(
        "Tool not found, installing rustup component {}...",
        component
    ));
    let mut install_cmd = Command::new("rustup");
    install_cmd.arg("component").arg("add").arg(component);
    install_cmd.current_dir(cwd);
    for (k, v) in env {
        install_cmd.env(k, v);
    }
    let install_result = run_subprocess(&mut install_cmd)?;
    if !install_result.status.success() {
        let stderr = String::from_utf8_lossy(&install_result.stderr);
        anyhow::bail!("Failed to install {} via rustup: {}", component, stderr);
    }
    debug::debug_log(&format!("{} installed via rustup, retrying...", binary));

    let mut cmd = Command::new(binary);
    cmd.args(args).current_dir(cwd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    run_subprocess(&mut cmd)
}

fn run_indexer_with_fallback(
    binary: &str,
    args: &[&str],
    cwd: &Path,
    env: &std::collections::HashMap<String, String>,
    npx_package: Option<&str>,
    go_package: Option<&str>,
    rustup_component: Option<&str>,
) -> anyhow::Result<std::process::Output> {
    let (success, result) = run_indexer_command(binary, args, cwd, env);
    if success {
        return Ok(result.unwrap());
    }

    if let Some(go_pkg) = go_package {
        return install_via_go_install(go_pkg, binary, args, cwd, env);
    }
    if let Some(component) = rustup_component {
        return install_via_rustup(component, binary, args, cwd, env);
    }
    if let Some(npx_pkg) = npx_package {
        return install_via_npx(npx_pkg, args, cwd, env);
    }

    if result.is_none() {
        anyhow::bail!("Binary '{}' not found and no fallback available", binary);
    }
    Ok(result.unwrap())
}

fn scip_version(binary: &Path) -> Option<(u32, u32, u32)> {
    let output = Command::new(binary).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    scip_tool::parse_scip_version(&format!("{}{}", stdout, stderr))
}

fn resolve_scip_binary() -> anyhow::Result<PathBuf> {
    scip_tool::ensure_scip_binary()
}

fn warn_old_scip(binary: &Path) {
    if SCIP_VERSION_WARNED.load(Ordering::Relaxed) {
        return;
    }
    if let Some(version) = scip_version(binary) {
        if version < (0, 8, 0) {
            SCIP_VERSION_WARNED.store(true, Ordering::Relaxed);
            eprintln!(
                "Warning: {} {}.{}.{} is older than 0.8.0; upgrade from https://github.com/scip-code/scip/releases if indexing fails.",
                binary.display(),
                version.0,
                version.1,
                version.2
            );
        }
    }
}

fn convert_scip_to_db(scip_path: &Path, db_path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if db_path.exists() {
        fs::remove_file(db_path)?;
    }

    let scip_binary = resolve_scip_binary()?;
    warn_old_scip(&scip_binary);

    let mut cmd = Command::new(&scip_binary);
    cmd.arg("expt-convert")
        .arg(scip_path)
        .arg("--output")
        .arg(db_path.file_name().unwrap())
        .current_dir(db_path.parent().unwrap());

    let output = run_subprocess(&mut cmd)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("{}", stderr);
        anyhow::bail!("Failed to convert index");
    }
    if !db_path.exists() {
        anyhow::bail!("Failed to convert index");
    }

    postprocess_index(db_path)?;
    Ok(())
}

fn postprocess_index(db_path: &Path) -> anyhow::Result<()> {
    let conn = Connection::open(db_path)?;
    conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    trim_unused_columns(&conn)?;
    trim_mentions_to_known_symbols(&conn)?;
    trim_defn_to_known_symbols(&conn)?;
    Ok(())
}

fn trim_unused_columns(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE documents_new (
            id INTEGER PRIMARY KEY,
            relative_path TEXT NOT NULL UNIQUE
        );
        INSERT INTO documents_new SELECT id, relative_path FROM documents;
        DROP TABLE documents;
        ALTER TABLE documents_new RENAME TO documents;
    ",
    )?;

    let exclude = symbols::sql_exclude_variable_symbols("symbol");
    conn.execute_batch(&format!(
        "CREATE TABLE global_symbols_new (
            id INTEGER PRIMARY KEY,
            symbol TEXT NOT NULL UNIQUE,
            display_name TEXT,
            kind INTEGER
        );
        INSERT INTO global_symbols_new
        SELECT id, symbol, display_name, kind FROM global_symbols
        WHERE {};
        DROP TABLE global_symbols;
        ALTER TABLE global_symbols_new RENAME TO global_symbols;",
        exclude
    ))?;

    Ok(())
}

fn trim_mentions_to_known_symbols(conn: &Connection) -> anyhow::Result<()> {
    let exists: bool = conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='mentions' LIMIT 1",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(());
    }

    conn.execute_batch(
        "
        CREATE TABLE mentions_new (
            chunk_id INTEGER NOT NULL,
            symbol_id INTEGER NOT NULL,
            role INTEGER NOT NULL,
            PRIMARY KEY (chunk_id, symbol_id, role)
        );
        INSERT INTO mentions_new (chunk_id, symbol_id, role)
        SELECT m.chunk_id, m.symbol_id, m.role
        FROM mentions m
        JOIN global_symbols g ON g.id = m.symbol_id;
        DROP TABLE mentions;
        ALTER TABLE mentions_new RENAME TO mentions;
    ",
    )?;

    Ok(())
}

fn trim_defn_to_known_symbols(conn: &Connection) -> anyhow::Result<()> {
    let exists: bool = conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='defn_enclosing_ranges' LIMIT 1",
        [],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(());
    }

    conn.execute_batch(
        "
        CREATE TABLE defn_enclosing_ranges_new (
            id INTEGER PRIMARY KEY,
            document_id INTEGER NOT NULL,
            symbol_id INTEGER NOT NULL,
            start_line INTEGER NOT NULL,
            start_char INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            end_char INTEGER NOT NULL
        );
        INSERT INTO defn_enclosing_ranges_new (
            id, document_id, symbol_id, start_line, start_char, end_line, end_char
        )
        SELECT d.id, d.document_id, d.symbol_id, d.start_line, d.start_char, d.end_line, d.end_char
        FROM defn_enclosing_ranges d
        JOIN global_symbols g ON g.id = d.symbol_id;
        DROP TABLE defn_enclosing_ranges;
        ALTER TABLE defn_enclosing_ranges_new RENAME TO defn_enclosing_ranges;
    ",
    )?;

    Ok(())
}

fn typescript_index_args(root: &Path, output_scip: &Path, projects: &[PathBuf]) -> Vec<String> {
    let mut args = vec![
        "index".to_string(),
        "--output".to_string(),
        output_scip.to_string_lossy().to_string(),
    ];
    if !root.join("tsconfig.json").exists() {
        args.insert(1, "--infer-tsconfig".to_string());
    }
    for project in projects {
        args.push(project.to_string_lossy().to_string());
    }
    args
}

fn index_workers() -> anyhow::Result<usize> {
    if let Ok(val) = std::env::var("SCIP_CLI_INDEX_WORKERS") {
        let workers: usize = val.parse().map_err(|_| {
            anyhow::anyhow!(
                "Invalid SCIP_CLI_INDEX_WORKERS: expected an integer, got {:?}",
                val
            )
        })?;
        return Ok(workers.max(1));
    }
    Ok(default_index_workers())
}

fn ts_index_batch_size() -> Option<usize> {
    if let Ok(val) = std::env::var("SCIP_CLI_TS_INDEX_BATCH_SIZE") {
        if let Ok(size) = val.parse() {
            if size > 0 && size <= MAX_TS_INDEX_BATCH_SIZE {
                return Some(size);
            }
        }
    }
    None
}

fn index_one_ts_project(
    root: &Path,
    project: &Path,
    work_dir: &Path,
    env: &std::collections::HashMap<String, String>,
) -> anyhow::Result<(String, Option<PathBuf>, Option<String>)> {
    fs::create_dir_all(work_dir)?;
    let label = if project == Path::new(".") {
        ".".to_string()
    } else {
        project.to_string_lossy().to_string()
    };
    let part_scip = work_dir.join("index.scip");
    let index_args = typescript_index_args(root, &part_scip, &[project.to_path_buf()]);
    let args_refs: Vec<&str> = index_args.iter().map(|s| s.as_str()).collect();

    let result = run_indexer_with_fallback(
        "scip-typescript",
        &args_refs,
        root,
        env,
        Some("@sourcegraph/scip-typescript"),
        None,
        None,
    )?;

    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();
        let error = if stderr.is_empty() {
            "indexing failed".to_string()
        } else {
            stderr
        };
        return Ok((label, None, Some(error)));
    }

    let db_path = work_dir.join("index.db");
    convert_scip_to_db(&part_scip, &db_path)?;
    Ok((label, Some(db_path), None))
}

fn index_ts_batch(
    root: &Path,
    projects: &[PathBuf],
    work_dir: &Path,
    env: &std::collections::HashMap<String, String>,
) -> anyhow::Result<(String, Option<PathBuf>, Option<String>)> {
    fs::create_dir_all(work_dir)?;
    let label = projects
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let part_scip = work_dir.join("index.scip");
    let index_args = typescript_index_args(root, &part_scip, projects);
    let args_refs: Vec<&str> = index_args.iter().map(|s| s.as_str()).collect();

    let result = run_indexer_with_fallback(
        "scip-typescript",
        &args_refs,
        root,
        env,
        Some("@sourcegraph/scip-typescript"),
        None,
        None,
    )?;

    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();
        let error = if stderr.is_empty() {
            "indexing failed".to_string()
        } else {
            stderr
        };
        return Ok((label, None, Some(error)));
    }

    let db_path = work_dir.join("index.db");
    convert_scip_to_db(&part_scip, &db_path)?;
    Ok((label, Some(db_path), None))
}

fn index_typescript(
    root: &Path,
    cache_dir: &Path,
    projects: &[PathBuf],
    env: &std::collections::HashMap<String, String>,
    replace: bool,
) -> anyhow::Result<(PathBuf, usize, usize, usize)> {
    let output_db = cache::index_db_path(cache_dir, replace);
    let workers = index_workers()?;
    let use_parallel = projects.len() > 1 && workers > 1;

    let tmpdir = tempfile::tempdir()?;
    let tmpdir_path = tmpdir.path();
    let mut part_dbs: Vec<(usize, PathBuf)> = Vec::new();
    let mut skipped = 0;
    let total = projects.len();
    let show_progress = total > PROGRESS_LOG_MIN_PROJECTS;

    let batch_size = ts_index_batch_size();
    let batches: Vec<Vec<PathBuf>> = if let Some(size) = batch_size {
        projects.chunks(size).map(|c| c.to_vec()).collect()
    } else {
        projects.iter().map(|p| vec![p.clone()]).collect()
    };

    if show_progress && use_parallel {
        eprintln!(
            "Indexing {} TypeScript projects ({} workers; merge is serial)...",
            total, workers
        );
    }

    if use_parallel {
        use std::sync::{Arc, Mutex};
        use std::thread;

        let part_dbs = Arc::new(Mutex::new(Vec::new()));
        let skipped = Arc::new(Mutex::new(0));
        let completed = Arc::new(Mutex::new(0));

        let mut handles = Vec::new();
        for (index, batch) in batches.iter().enumerate() {
            let root = root.to_path_buf();
            let batch = batch.clone();
            let work_dir = tmpdir_path.join(format!("part-{}", index + 1));
            let env = env.clone();
            let part_dbs = Arc::clone(&part_dbs);
            let skipped = Arc::clone(&skipped);
            let completed = Arc::clone(&completed);

            let handle = thread::spawn(move || {
                let result = if batch.len() == 1 {
                    index_one_ts_project(&root, &batch[0], &work_dir, &env)
                } else {
                    index_ts_batch(&root, &batch, &work_dir, &env)
                };
                let mut completed = completed.lock().unwrap();
                *completed += batch.len();

                match result {
                    Ok((label, Some(db_path), _)) => {
                        part_dbs.lock().unwrap().push((index + 1, db_path));
                        if show_progress {
                            eprintln!("Indexed {}/{}: {}", *completed, total, label);
                        }
                    }
                    Ok((label, None, Some(error))) => {
                        *skipped.lock().unwrap() += batch.len();
                        eprintln!("Warning: skipped {}: {}", label, error);
                    }
                    _ => {
                        *skipped.lock().unwrap() += batch.len();
                    }
                }
            });
            handles.push(handle);
        }

        for handle in handles {
            handle.join().unwrap();
        }

        let mut part_dbs = Arc::try_unwrap(part_dbs).unwrap().into_inner().unwrap();
        part_dbs.sort_by_key(|(idx, _)| *idx);
        let skipped = Arc::try_unwrap(skipped).unwrap().into_inner().unwrap();

        if part_dbs.is_empty() {
            anyhow::bail!("Failed to index project");
        }

        let part_db_paths: Vec<PathBuf> = part_dbs.into_iter().map(|(_, path)| path).collect();
        if part_db_paths.len() == 1 {
            fs::copy(&part_db_paths[0], &output_db)?;
        } else {
            merge::merge_sqlite_indexes(&part_db_paths, &output_db)?;
        }

        Ok((output_db, part_db_paths.len(), skipped, total))
    } else {
        for (index, batch) in batches.iter().enumerate() {
            let label = batch
                .iter()
                .map(|p| {
                    if p == Path::new(".") {
                        ".".to_string()
                    } else {
                        p.to_string_lossy().to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            if show_progress {
                eprintln!("Indexing {}/{}: {}", index + 1, batches.len(), label);
            }
            let work_dir = tmpdir_path.join(format!("part-{}", index + 1));
            let result = if batch.len() == 1 {
                index_one_ts_project(root, &batch[0], &work_dir, env)?
            } else {
                index_ts_batch(root, batch, &work_dir, env)?
            };
            let (label, db_path, error) = result;
            if let Some(db_path) = db_path {
                part_dbs.push((index + 1, db_path));
            } else {
                skipped += batch.len();
                if let Some(error) = error {
                    eprintln!("Warning: skipped {}: {}", label, error);
                }
            }
        }

        if part_dbs.is_empty() {
            anyhow::bail!("Failed to index project");
        }

        part_dbs.sort_by_key(|(idx, _)| *idx);
        let part_db_paths: Vec<PathBuf> = part_dbs.into_iter().map(|(_, path)| path).collect();
        if part_db_paths.len() == 1 {
            fs::copy(&part_db_paths[0], &output_db)?;
        } else {
            merge::merge_sqlite_indexes(&part_db_paths, &output_db)?;
        }

        Ok((output_db, part_db_paths.len(), skipped, total))
    }
}

fn index_project(
    root: &Path,
    lang: Language,
    cache_dir: &Path,
    replace: bool,
    log: bool,
) -> anyhow::Result<(PathBuf, usize, usize)> {
    fs::create_dir_all(cache_dir)?;
    let root = root.canonicalize()?;
    let env = indexer_env(Some(&root));

    if lang == Language::TypeScript {
        let projects = typescript_projects(&root)?;
        let (output_db, _indexed, skipped, total) =
            index_typescript(&root, cache_dir, &projects, &env, replace)?;
        if log {
            log_index_complete(
                &output_db,
                "typescript",
                if total > 1 { Some(total) } else { None },
                skipped,
            );
        }
        return Ok((output_db, skipped, total));
    }

    let tmpdir = tempfile::tempdir()?;
    let index_scip = tmpdir.path().join("index.scip");
    let index_scip_str = index_scip.to_string_lossy();

    match lang {
        Language::Python => {
            let args = vec!["index", ".", "--output", index_scip_str.as_ref()];
            let result = run_indexer_with_fallback(
                "scip-python",
                &args,
                &root,
                &env,
                Some("@sourcegraph/scip-python"),
                None,
                None,
            )?;

            if !result.status.success() {
                let stderr = String::from_utf8_lossy(&result.stderr);
                eprintln!("{}", stderr);
                anyhow::bail!("Failed to index project");
            }
        }
        Language::Golang => {
            let modules = discover::discover_golang_modules(&root);
            if modules.is_empty() {
                anyhow::bail!("No Go modules found in project");
            }

            let mut part_dbs = Vec::new();
            for (idx, module) in modules.iter().enumerate() {
                let module_path = root.join(module);
                let part_scip = tmpdir.path().join(format!("part-{}.scip", idx));
                let part_scip_str = part_scip.to_string_lossy();
                let args = vec!["index", ".", "--output", part_scip_str.as_ref()];

                let result = run_indexer_with_fallback(
                    "scip-go",
                    &args,
                    &module_path,
                    &env,
                    None,
                    Some("github.com/sourcegraph/scip-go"),
                    None,
                )?;

                if !result.status.success() {
                    let stderr = String::from_utf8_lossy(&result.stderr);
                    eprintln!(
                        "Warning: failed to index Go module {}: {}",
                        module.display(),
                        stderr
                    );
                    continue;
                }

                let part_db = tmpdir.path().join(format!("part-{}.db", idx));
                convert_scip_to_db(&part_scip, &part_db)?;
                part_dbs.push(part_db);
            }

            if part_dbs.is_empty() {
                anyhow::bail!("Failed to index any Go modules");
            }

            let out = cache::index_db_path(cache_dir, replace);
            if part_dbs.len() == 1 {
                fs::rename(&part_dbs[0], &out)?;
            } else {
                merge::merge_sqlite_indexes(&part_dbs, &out)?;
            }

            if log {
                log_index_complete(
                    &out,
                    "go",
                    if part_dbs.len() > 1 {
                        Some(part_dbs.len())
                    } else {
                        None
                    },
                    0,
                );
            }
            return Ok((out, 0, part_dbs.len()));
        }
        Language::Rust => {
            let crates = discover::discover_rust_crates(&root);
            if crates.is_empty() {
                anyhow::bail!("No Rust crates found in project");
            }

            let mut part_dbs = Vec::new();
            for (idx, crate_path) in crates.iter().enumerate() {
                let crate_full_path = root.join(crate_path);
                let part_scip = tmpdir.path().join(format!("part-{}.scip", idx));
                let part_scip_str = part_scip.to_string_lossy();
                let args = vec!["index", ".", "--output", part_scip_str.as_ref()];

                let result = run_indexer_with_fallback(
                    "rust-analyzer",
                    &args,
                    &crate_full_path,
                    &env,
                    None,
                    None,
                    Some("rust-analyzer"),
                )?;

                if !result.status.success() {
                    let stderr = String::from_utf8_lossy(&result.stderr);
                    eprintln!(
                        "Warning: failed to index Rust crate {}: {}",
                        crate_path.display(),
                        stderr
                    );
                    continue;
                }

                let part_db = tmpdir.path().join(format!("part-{}.db", idx));
                convert_scip_to_db(&part_scip, &part_db)?;
                part_dbs.push(part_db);
            }

            if part_dbs.is_empty() {
                anyhow::bail!("Failed to index any Rust crates");
            }

            let out = cache::index_db_path(cache_dir, replace);
            if part_dbs.len() == 1 {
                fs::rename(&part_dbs[0], &out)?;
            } else {
                merge::merge_sqlite_indexes(&part_dbs, &out)?;
            }

            if log {
                log_index_complete(
                    &out,
                    "rust",
                    if part_dbs.len() > 1 {
                        Some(part_dbs.len())
                    } else {
                        None
                    },
                    0,
                );
            }
            return Ok((out, 0, part_dbs.len()));
        }
        Language::TypeScript => unreachable!(),
    }

    let out = cache::index_db_path(cache_dir, replace);
    convert_scip_to_db(&index_scip, &out)?;
    if log {
        log_index_complete(&out, lang.as_str(), None, 0);
    }
    Ok((out, 0, 1))
}

pub fn get_db(project_root: Option<&Path>) -> anyhow::Result<Connection> {
    let db_path = cache::find_db(project_root);

    if let Some(db_path) = db_path {
        let conn = Connection::open(&db_path)?;
        crate::sql::configure_read_connection(&conn);
        return Ok(conn);
    }

    let (root, lang) = crate::project::find_project_root_and_language(project_root)
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    let cache_dir = cache::get_cache_dir(&root);
    let _lock = cache::IndexBuildLock::acquire(&cache_dir)?;

    let db_path = cache::find_db(Some(&root));
    if db_path.is_none() {
        cache::cleanup_in_progress_index(&cache_dir);
        match index_project(&root, lang, &cache_dir, true, false) {
            Ok((_output_db, skipped, total)) => {
                cache::promote_next_index(&cache_dir)?;
                log_index_complete(
                    &cache::index_db_path(&cache_dir, false),
                    lang.as_str(),
                    if total > 1 { Some(total) } else { None },
                    skipped,
                );
            }
            Err(e) => {
                cache::cleanup_in_progress_index(&cache_dir);
                return Err(e);
            }
        }
    }

    let db_path = cache::find_db(Some(&root))
        .ok_or_else(|| anyhow::anyhow!("No index.db found after indexing"))?;
    let conn = Connection::open(&db_path)?;
    crate::sql::configure_read_connection(&conn);
    Ok(conn)
}

pub fn reindex(project_root: &Path, _paths: &[String]) -> anyhow::Result<()> {
    let (root, lang) = crate::project::find_project_root_and_language(Some(project_root))
        .ok_or_else(|| anyhow::anyhow!("Could not find project root"))?;

    let cache_dir = cache::get_cache_dir(&root);
    let _lock = cache::IndexBuildLock::acquire(&cache_dir)?;

    // Remove existing index
    let existing_db = cache::find_db(Some(&root));
    if let Some(db_path) = existing_db {
        std::fs::remove_file(&db_path).ok();
    }

    // Re-index
    match index_project(&root, lang, &cache_dir, true, true) {
        Ok((_output_db, skipped, total)) => {
            cache::promote_next_index(&cache_dir)?;
            log_index_complete(
                &cache::index_db_path(&cache_dir, false),
                lang.as_str(),
                if total > 1 { Some(total) } else { None },
                skipped,
            );
        }
        Err(e) => {
            cache::cleanup_in_progress_index(&cache_dir);
            return Err(e);
        }
    }

    Ok(())
}
