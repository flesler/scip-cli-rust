use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    TypeScript,
    Python,
    Golang,
    Rust,
}

impl Language {
    pub fn as_str(&self) -> &'static str {
        match self {
            Language::TypeScript => "typescript",
            Language::Python => "python",
            Language::Golang => "golang",
            Language::Rust => "rust",
        }
    }
}

pub fn find_project_root_and_language(
    start_dir: Option<&Path>,
) -> Option<(std::path::PathBuf, Language)> {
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
        if d.join("go.mod").exists() {
            return Some((d.clone(), Language::Golang));
        }
        if d.join("Cargo.toml").exists() {
            return Some((d.clone(), Language::Rust));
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

#[allow(dead_code)]
pub fn detect_language(project_root: &Path) -> Option<Language> {
    find_project_root_and_language(Some(project_root)).map(|(_, lang)| lang)
}
