use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;
use reqwest::blocking::Client;
use tar::Archive;

const SCIP_RELEASES_API: &str = "https://api.github.com/repos/scip-code/scip/releases";
const SCIP_PINNED_MINOR: &str = "0.8";
const SCIP_RELEASE_FALLBACK_TAG: &str = "v0.8.1";
const MIN_SCIP_VERSION: (u32, u32, u32) = (0, 8, 0);

pub fn cached_scip_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".cache").join("scip-cli").join("bin").join("scip")
}

pub fn parse_scip_version(output: &str) -> Option<(u32, u32, u32)> {
    let re = regex::Regex::new(r"v?(\d+)\.(\d+)\.(\d+)").ok()?;
    let caps = re.captures(output)?;
    let major = caps.get(1)?.as_str().parse().ok()?;
    let minor = caps.get(2)?.as_str().parse().ok()?;
    let patch = caps.get(3)?.as_str().parse().ok()?;
    Some((major, minor, patch))
}

fn scip_version_at(path: &Path) -> Option<(u32, u32, u32)> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    parse_scip_version(&format!("{}{}", stdout, stderr))
}

fn path_scip_binary() -> Option<PathBuf> {
    let output = Command::new("which").arg("scip").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path_str.is_empty() {
        return None;
    }
    Some(PathBuf::from(path_str))
}

fn latest_release_tag() -> String {
    let client = Client::new();
    let response = client
        .get(SCIP_RELEASES_API)
        .timeout(std::time::Duration::from_secs(30))
        .send();
    
    if let Ok(resp) = response {
        if let Ok(releases) = resp.json::<Vec<serde_json::Value>>() {
            for release in releases {
                if let Some(tag) = release.get("tag_name").and_then(|t| t.as_str()) {
                    if tag.starts_with(&format!("v{}.", SCIP_PINNED_MINOR)) {
                        return tag.to_string();
                    }
                }
            }
        }
    }
    
    SCIP_RELEASE_FALLBACK_TAG.to_string()
}

fn release_base(tag: &str) -> String {
    format!("https://github.com/scip-code/scip/releases/download/{}", tag)
}

fn platform_archive() -> anyhow::Result<String> {
    let system = std::env::consts::OS.to_lowercase();
    let machine = std::env::consts::ARCH.to_lowercase();
    
    let arch = if machine.contains("x86_64") || machine.contains("amd64") {
        "amd64"
    } else if machine.contains("aarch64") || machine.contains("arm64") {
        "arm64"
    } else {
        anyhow::bail!("Unsupported platform for auto-install: {}/{}", system, machine);
    };
    
    if system == "macos" || system == "darwin" {
        Ok(format!("scip-darwin-{}.tar.gz", arch))
    } else if system == "linux" {
        Ok(format!("scip-linux-{}.tar.gz", arch))
    } else {
        anyhow::bail!("Unsupported platform for auto-install: {}", system)
    }
}

fn download_scip_binary(dest: &Path) -> anyhow::Result<()> {
    let release_tag = latest_release_tag();
    let archive_name = platform_archive()?;
    let url = format!("{}/{}", release_base(&release_tag), archive_name);
    
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    
    eprintln!("Downloading scip {} from GitHub releases...", release_tag);
    
    let client = Client::new();
    let response = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(120))
        .send()?;
    
    let data = response.bytes()?;
    
    let tmpdir = tempfile::tempdir()?;
    let archive_path = tmpdir.path().join(&archive_name);
    fs::write(&archive_path, &data)?;
    
    let file = fs::File::open(&archive_path)?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    
    let mut scip_member = None;
    for entry in archive.entries()? {
        let entry = entry?;
        let path = entry.path()?.to_path_buf();
        let path_str = path.to_string_lossy();
        if path_str == "scip" || path_str.ends_with("/scip") {
            scip_member = Some(entry);
            break;
        }
    }
    
    if let Some(mut member) = scip_member {
        member.unpack(dest)?;
    } else {
        anyhow::bail!("scip archive did not contain a scip binary");
    }
    
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(dest)?.permissions();
        let mode = perms.mode() | 0o755;
        perms.set_mode(mode);
        fs::set_permissions(dest, perms)?;
    }
    
    Ok(())
}

pub fn ensure_scip_binary() -> anyhow::Result<PathBuf> {
    let cached = cached_scip_path();
    if cached.is_file() {
        if let Some(version) = scip_version_at(&cached) {
            if version >= MIN_SCIP_VERSION {
                return Ok(cached);
            }
        }
    }
    
    if let Some(path_binary) = path_scip_binary() {
        if let Some(version) = scip_version_at(&path_binary) {
            if version >= MIN_SCIP_VERSION {
                return Ok(path_binary);
            }
        } else if path_binary.is_file() {
            eprintln!(
                "Warning: 'scip' on PATH is not the SCIP indexer \
                (brew install scip installs an unrelated solver). \
                Downloading the correct binary..."
            );
        }
    }
    
    if cached.is_file() {
        fs::remove_file(&cached)?;
    }
    
    if let Err(e) = download_scip_binary(&cached) {
        anyhow::bail!(
            "scip CLI not found and auto-download failed. \
            Install manually from https://github.com/scip-code/scip/releases. \
            Reason: {}",
            e
        );
    }
    
    let version = scip_version_at(&cached)
        .ok_or_else(|| anyhow::anyhow!("Downloaded scip binary failed version check"))?;
    if version < MIN_SCIP_VERSION {
        anyhow::bail!("Downloaded scip binary failed version check");
    }
    
    Ok(cached)
}
