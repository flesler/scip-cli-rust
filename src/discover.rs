use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const SKIP_DIR_NAMES: &[&str] = &[
    "node_modules",
    ".git",
    "dist",
    "build",
    ".next",
    "coverage",
    ".cache",
    "vendor",
    ".turbo",
    ".nx",
    "tmp",
    ".venv",
    "venv",
];

fn read_json(path: &Path) -> Option<serde_json::Value> {
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

fn tsconfig_project_root(path: &Path) -> bool {
    let data = match read_json(path) {
        Some(d) => d,
        None => return false,
    };
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with("tsconfig.")
        && name != "tsconfig.json"
        && data.get("include").is_none()
        && data.get("files").is_none()
        && data.get("references").is_none()
    {
        return false;
    }
    data.get("include").is_some()
        || data.get("files").is_some()
        || data.get("references").is_some()
        || name == "tsconfig.json"
}

fn tsconfig_covers_subdirectories(tsconfig_path: &Path) -> bool {
    let data = match read_json(tsconfig_path) {
        Some(d) => d,
        None => return false,
    };
    let include = match data.get("include") {
        Some(v) => v,
        None => return false,
    };

    // Handle both string and array formats
    let patterns: Vec<&str> = if let Some(s) = include.as_str() {
        vec![s]
    } else if let Some(arr) = include.as_array() {
        arr.iter().filter_map(|v| v.as_str()).collect()
    } else {
        return false;
    };

    if patterns.is_empty() {
        return false;
    }
    patterns
        .iter()
        .any(|pattern| pattern.contains("**") || pattern.contains('/'))
}

fn walk_tsconfig_projects(root: &Path) -> Vec<PathBuf> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut projects = Vec::new();

    for entry in WalkDir::new(&root).into_iter().filter_entry(|e| {
        // Always keep the root directory itself
        if e.path() == root {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        !SKIP_DIR_NAMES.contains(&name.as_ref()) && !name.starts_with('.')
    }) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if !name.starts_with("tsconfig") || !name.ends_with(".json") {
            continue;
        }
        let tsconfig = entry.path();
        if !tsconfig_project_root(tsconfig) {
            continue;
        }
        let project_dir = tsconfig.parent().unwrap();
        let project_dir = project_dir
            .canonicalize()
            .unwrap_or_else(|_| project_dir.to_path_buf());
        if project_dir.strip_prefix(&root).is_err() {
            continue;
        }
        projects.push(project_dir);
    }

    projects
}

fn dedupe_nested(projects: &[PathBuf]) -> Vec<PathBuf> {
    if projects.len() <= 1 {
        return projects.to_vec();
    }
    let mut resolved: Vec<PathBuf> = projects
        .iter()
        .map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()))
        .collect();
    resolved.sort();
    resolved.dedup();

    resolved
        .iter()
        .filter(|candidate| {
            !resolved
                .iter()
                .any(|other| other != *candidate && other.starts_with(candidate))
        })
        .cloned()
        .collect()
}

pub fn discover_typescript_projects(root: &Path) -> Vec<PathBuf> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let discovered = dedupe_nested(&walk_tsconfig_projects(&root));

    if !discovered.is_empty() {
        let mut relative: Vec<PathBuf> = discovered
            .iter()
            .filter_map(|p| {
                p.strip_prefix(&root).ok().map(|r| {
                    if r.as_os_str().is_empty() {
                        PathBuf::from(".")
                    } else {
                        r.to_path_buf()
                    }
                })
            })
            .collect();
        relative.sort();
        relative.dedup();

        if should_index_root_alongside_projects(&root, &relative)
            && !relative.contains(&PathBuf::from("."))
        {
            relative.insert(0, PathBuf::from("."));
        }
        return relative;
    }

    vec![PathBuf::from(".")]
}

pub fn should_index_root_alongside_projects(root: &Path, projects: &[PathBuf]) -> bool {
    if projects.is_empty() || projects == [PathBuf::from(".")] {
        return false;
    }
    let root_tsconfig = root.join("tsconfig.json");
    if !root_tsconfig.is_file() {
        return false;
    }
    tsconfig_covers_subdirectories(&root_tsconfig)
}

fn walk_marker_files(root: &Path, marker_names: &[&str]) -> Vec<PathBuf> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut found = Vec::new();

    for entry in WalkDir::new(&root).into_iter().filter_entry(|e| {
        if e.path() == root {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        !SKIP_DIR_NAMES.contains(&name.as_ref()) && !name.starts_with('.')
    }) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if !marker_names.iter().any(|m| *m == name.as_ref()) {
            continue;
        }
        let project_dir = entry.path().parent().unwrap();
        let project_dir = project_dir
            .canonicalize()
            .unwrap_or_else(|_| project_dir.to_path_buf());
        if project_dir.strip_prefix(&root).is_err() {
            continue;
        }
        let relative = project_dir
            .strip_prefix(&root)
            .map(|r| {
                if r.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    r.to_path_buf()
                }
            })
            .unwrap_or_else(|_| project_dir.clone());
        found.push(relative);
    }

    found
}

pub fn discover_golang_modules(root: &Path) -> Vec<PathBuf> {
    let mut modules = walk_marker_files(root, &["go.mod"]);
    if modules.is_empty() {
        return vec![PathBuf::from(".")];
    }
    modules.sort();
    modules.dedup();
    modules
}

#[allow(dead_code)]
pub fn discover_python_projects(root: &Path) -> Vec<PathBuf> {
    let mut projects = walk_marker_files(root, &["pyproject.toml", "setup.py"]);
    if projects.is_empty() {
        return vec![PathBuf::from(".")];
    }
    projects.sort();
    projects.dedup();
    projects
}

pub fn discover_rust_crates(root: &Path) -> Vec<PathBuf> {
    let mut crates = walk_marker_files(root, &["Cargo.toml"]);
    if crates.is_empty() {
        return vec![PathBuf::from(".")];
    }
    crates.sort();
    crates.dedup();
    crates
}
