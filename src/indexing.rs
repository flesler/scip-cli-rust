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

const INDEX_TIMEOUT: u64 = 300;
const DEFAULT_MAX_HEAP_MB: u32 = 8192;
const PROGRESS_LOG_MIN_PROJECTS: usize = 10;
const SCIP_TYPESCRIPT_VERSION: &str = "0.4.0";
const SCIP_PYTHON_VERSION: &str = "0.6.6";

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

pub fn log_index_complete(
    db_path: &Path,
    lang: &str,
    projects: Option<usize>,
    skipped: usize,
) {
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
    eprintln!("Indexed {} ({}, {}{})", db_path.display(), size, lang, suffix);
}

fn run_subprocess(cmd: &mut Command) -> anyhow::Result<std::process::Output> {
    let output = cmd.output()?;
    Ok(output)
}

fn parse_heap_mb(value: &str, source: &str) -> anyhow::Result<u32> {
    let parsed: u32 = value
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid {}: expected a positive integer, got {:?}", source, value))?;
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

fn run_with_fallback(
    binary: &str,
    npx_package: &str,
    cwd: &Path,
    args: &[&str],
    env: &std::collections::HashMap<String, String>,
    npx_version: Option<&str>,
) -> anyhow::Result<std::process::Output> {
    let npx_spec = if let Some(v) = npx_version {
        format!("{}@~{}", npx_package, v)
    } else {
        npx_package.to_string()
    };
    
    let run_npx = || -> anyhow::Result<std::process::Output> {
        debug::debug_log("Tool not found, trying npx (will download automatically)...");
        let mut cmd = Command::new("npx");
        cmd.arg("-y").arg(&npx_spec);
        for arg in args {
            cmd.arg(arg);
        }
        cmd.current_dir(cwd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let output = run_subprocess(&mut cmd)?;
        Ok(output)
    };
    
    match Command::new(binary).args(args).current_dir(cwd).envs(env).output() {
        Ok(output) => {
            if output.status.success() {
                Ok(output)
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if stderr.to_lowercase().contains("not found") {
                    run_npx()
                } else {
                    Ok(output)
                }
            }
        }
        Err(_) => run_npx(),
    }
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
    trim_unused_columns(&conn)?;
    trim_mentions_to_known_symbols(&conn)?;
    trim_defn_to_known_symbols(&conn)?;
    conn.execute_batch("COMMIT")?;
    Ok(())
}

fn trim_unused_columns(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch("
        CREATE TABLE documents_new (
            id INTEGER PRIMARY KEY,
            relative_path TEXT NOT NULL UNIQUE
        );
        INSERT INTO documents_new SELECT id, relative_path FROM documents;
        DROP TABLE documents;
        ALTER TABLE documents_new RENAME TO documents;
    ")?;
    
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
    
    conn.execute_batch("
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
    ")?;
    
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
    
    conn.execute_batch("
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
    ")?;
    
    Ok(())
}

fn typescript_index_args(root: &Path, output_scip: &Path, projects: &[PathBuf]) -> Vec<String> {
    let mut args = vec!["index".to_string(), "--output".to_string(), output_scip.to_string_lossy().to_string()];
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
        let workers: usize = val
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid SCIP_CLI_INDEX_WORKERS: expected an integer, got {:?}", val))?;
        return Ok(workers.max(1));
    }
    Ok(default_index_workers())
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
    
    let result = run_with_fallback(
        "scip-typescript",
        "@sourcegraph/scip-typescript",
        root,
        &args_refs,
        env,
        Some(SCIP_TYPESCRIPT_VERSION),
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
        for (index, project) in projects.iter().enumerate() {
            let root = root.to_path_buf();
            let project = project.clone();
            let work_dir = tmpdir_path.join(format!("part-{}", index + 1));
            let env = env.clone();
            let part_dbs = Arc::clone(&part_dbs);
            let skipped = Arc::clone(&skipped);
            let completed = Arc::clone(&completed);
            
            let handle = thread::spawn(move || {
                let result = index_one_ts_project(&root, &project, &work_dir, &env);
                let mut completed = completed.lock().unwrap();
                *completed += 1;
                
                match result {
                    Ok((label, Some(db_path), _)) => {
                        part_dbs.lock().unwrap().push((index + 1, db_path));
                        if show_progress {
                            eprintln!("Indexed {}/{}: {}", *completed, total, label);
                        }
                    }
                    Ok((label, None, Some(error))) => {
                        *skipped.lock().unwrap() += 1;
                        eprintln!("Warning: skipped {}: {}", label, error);
                    }
                    _ => {
                        *skipped.lock().unwrap() += 1;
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
        for (index, project) in projects.iter().enumerate() {
            let label = if project == Path::new(".") {
                ".".to_string()
            } else {
                project.to_string_lossy().to_string()
            };
            if show_progress {
                eprintln!("Indexing {}/{}: {}", index + 1, total, label);
            }
            let work_dir = tmpdir_path.join(format!("part-{}", index + 1));
            let (label, db_path, error) = index_one_ts_project(root, project, &work_dir, env)?;
            if let Some(db_path) = db_path {
                part_dbs.push((index + 1, db_path));
            } else {
                skipped += 1;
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
    
    if lang == Language::Python {
        let index_scip_str = index_scip.to_string_lossy();
        let args = vec!["index", ".", "--output", index_scip_str.as_ref()];
        let result = run_with_fallback(
            "scip-python",
            "@sourcegraph/scip-python",
            &root,
            &args,
            &env,
            Some(SCIP_PYTHON_VERSION),
        )?;
        
        if !result.status.success() {
            let stderr = String::from_utf8_lossy(&result.stderr);
            eprintln!("{}", stderr);
            anyhow::bail!("Failed to index project");
        }
    } else {
        anyhow::bail!("Unsupported language '{:?}'", lang);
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
            Ok((output_db, skipped, total)) => {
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
        Ok((output_db, skipped, total)) => {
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
