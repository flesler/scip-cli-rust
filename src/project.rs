use std::path::Path;
use std::fs;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    TypeScript,
    Python,
}

impl Language {
    pub fn as_str(&self) -> &'static str {
        match self {
            Language::TypeScript => "typescript",
            Language::Python => "python",
        }
    }
}

pub fn find_project_root_and_language(start_dir: Option<&Path>) -> Option<(std::path::PathBuf, Language)> {
    let mut d = if let Some(dir) = start_dir {
        dir.to_path_buf()
    } else {
        std::env::current_dir().ok()?
    };
    d = d.canonicalize().ok()?;

    loop {
        if d.join("package.json").exists() || d.join("tsconfig.json").exists() {
            return Some((d.clone(), Language::TypeScript));
        }
        if d.join("pyproject.toml").exists() || d.join("setup.py").exists() {
            return Some((d.clone(), Language::Python));
        }
        if !d.pop() {
            break;
        }
    }
    None
}

pub fn find_project_root(start_dir: Option<&Path>) -> Option<std::path::PathBuf> {
    find_project_root_and_language(start_dir).map(|(root, _)| root)
}

pub fn detect_language(project_root: &Path) -> Option<Language> {
    find_project_root_and_language(Some(project_root)).map(|(_, lang)| lang)
}
