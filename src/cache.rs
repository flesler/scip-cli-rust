use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::project;

pub const INDEX_DB: &str = "index.db";
pub const INDEX_DB_NEXT: &str = "index.db.next";
pub const CACHE_SLUG_MAX_LEN: usize = 48;
pub const INDEX_LOCK: &str = ".index.lock";
pub const ROOT_HASH_LEN: usize = 12;

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn project_root_hash(project_root: &Path) -> String {
    let resolved = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    let result = hasher.finalize();
    to_hex(&result[..ROOT_HASH_LEN / 2])
}

pub struct IndexBuildLock {
    _file: fs::File,
}

impl IndexBuildLock {
    pub fn acquire(cache_dir: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(cache_dir)?;
        let lock_path = cache_dir.join(INDEX_LOCK);
        let file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&lock_path)?;

        // Use flock via nix-style raw fd operation
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let fd = file.as_raw_fd();
            let ret = unsafe { libc::flock(fd, libc::LOCK_EX) };
            if ret != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }

        Ok(IndexBuildLock { _file: file })
    }
}

impl Drop for IndexBuildLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let fd = self._file.as_raw_fd();
            unsafe {
                libc::flock(fd, libc::LOCK_UN);
            }
        }
    }
}

pub fn index_db_path(cache_dir: &Path, replace: bool) -> PathBuf {
    cache_dir.join(if replace { INDEX_DB_NEXT } else { INDEX_DB })
}

fn unlink_sqlite_sidecars(db_path: &Path) {
    for suffix in &["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", db_path.display(), suffix));
        if sidecar.is_file() {
            fs::remove_file(&sidecar).ok();
        }
    }
}

pub fn cleanup_in_progress_index(cache_dir: &Path) {
    let next_db = index_db_path(cache_dir, true);
    if next_db.is_file() {
        fs::remove_file(&next_db).ok();
    }
    unlink_sqlite_sidecars(&next_db);
}

pub fn promote_next_index(cache_dir: &Path) -> anyhow::Result<()> {
    let next_db = index_db_path(cache_dir, true);
    let live_db = index_db_path(cache_dir, false);

    if !next_db.is_file() {
        return Err(anyhow::anyhow!("index.db.next is missing"));
    }

    unlink_sqlite_sidecars(&live_db);
    unlink_sqlite_sidecars(&next_db);
    fs::rename(&next_db, &live_db)?;
    Ok(())
}

static SLUG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9._-]+").unwrap());

pub fn project_cache_slug(project_root: &Path) -> String {
    let root = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let slug_base = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");

    let mut slug = SLUG_RE.replace_all(slug_base, "-").to_string();
    slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        slug = "project".to_string();
    }

    if slug.len() > CACHE_SLUG_MAX_LEN {
        slug = slug[..CACHE_SLUG_MAX_LEN].trim_end_matches('-').to_string();
    }

    let digest = project_root_hash(&root)[..6].to_string();
    format!("{}-{}", slug, digest)
}

pub fn get_cache_dir(project_root: &Path) -> PathBuf {
    let root = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home)
        .join(".cache")
        .join("scip-cli")
        .join("projects")
        .join(project_cache_slug(&root))
}

pub fn find_db(project_root: Option<&Path>) -> Option<PathBuf> {
    let root = match project_root {
        Some(r) => r.to_path_buf(),
        None => project::find_project_root(None)?,
    };
    let cache = index_db_path(&get_cache_dir(&root), false);
    if cache.is_file() {
        Some(cache)
    } else {
        None
    }
}
