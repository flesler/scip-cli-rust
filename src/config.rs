// Project configuration for scip-cli

use std::path::Path;

use serde::Deserialize;

pub const CONFIG_FILENAME: &str = ".scip-cli.json";

#[derive(Debug, Clone, Default)]
pub struct ProjectSettings {
    pub max_heap_mb: Option<i64>,
    pub index_roots: Vec<String>,
    pub only_index_roots: bool,
    pub exclude_globs: Vec<String>,
}

#[derive(Deserialize)]
struct RawConfig {
    #[serde(rename = "maxHeapMb")]
    max_heap_mb: Option<serde_json::Value>,
    #[serde(rename = "indexRoots")]
    index_roots: Option<serde_json::Value>,
    #[serde(rename = "onlyIndexRoots")]
    only_index_roots: Option<serde_json::Value>,
    #[serde(rename = "excludeGlobs")]
    exclude_globs: Option<serde_json::Value>,
}

pub fn load_project_config(project_root: &Path) -> anyhow::Result<ProjectSettings> {
    let path = project_root.join(CONFIG_FILENAME);
    if !path.is_file() {
        return Ok(ProjectSettings::default());
    }

    let text = std::fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("Invalid {}: {}", CONFIG_FILENAME, e))?;
    let raw: RawConfig = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("Invalid {}: {}", CONFIG_FILENAME, e))?;

    let max_heap_mb = match raw.max_heap_mb {
        Some(serde_json::Value::Number(n)) => {
            let v = n.as_i64().ok_or_else(|| {
                anyhow::anyhow!(
                    "Invalid {}: maxHeapMb must be a positive integer",
                    CONFIG_FILENAME
                )
            })?;
            if v <= 0 {
                return Err(anyhow::anyhow!(
                    "Invalid {}: maxHeapMb must be a positive integer",
                    CONFIG_FILENAME
                ));
            }
            Some(v)
        }
        None => None,
        Some(_) => {
            return Err(anyhow::anyhow!(
                "Invalid {}: maxHeapMb must be a positive integer",
                CONFIG_FILENAME
            ));
        }
    };

    let index_roots = match raw.index_roots {
        Some(serde_json::Value::Array(arr)) => arr
            .into_iter()
            .map(|v| match v {
                serde_json::Value::String(s) => Ok(s),
                _ => Err(anyhow::anyhow!(
                    "Invalid {}: indexRoots must be a string array",
                    CONFIG_FILENAME
                )),
            })
            .collect::<anyhow::Result<Vec<String>>>()?,
        None => Vec::new(),
        Some(_) => {
            return Err(anyhow::anyhow!(
                "Invalid {}: indexRoots must be a string array",
                CONFIG_FILENAME
            ));
        }
    };

    let only_index_roots = match raw.only_index_roots {
        Some(serde_json::Value::Bool(b)) => b,
        None => false,
        Some(_) => {
            return Err(anyhow::anyhow!(
                "Invalid {}: onlyIndexRoots must be a boolean",
                CONFIG_FILENAME
            ));
        }
    };

    let exclude_globs = match raw.exclude_globs {
        Some(serde_json::Value::Array(arr)) => arr
            .into_iter()
            .map(|v| match v {
                serde_json::Value::String(s) => Ok(s),
                _ => Err(anyhow::anyhow!(
                    "Invalid {}: excludeGlobs must be a string array",
                    CONFIG_FILENAME
                )),
            })
            .collect::<anyhow::Result<Vec<String>>>()?,
        None => Vec::new(),
        Some(_) => {
            return Err(anyhow::anyhow!(
                "Invalid {}: excludeGlobs must be a string array",
                CONFIG_FILENAME
            ));
        }
    };

    Ok(ProjectSettings {
        max_heap_mb,
        index_roots,
        only_index_roots,
        exclude_globs,
    })
}

pub fn resolve_index_roots(
    project_root: &Path,
    settings: &ProjectSettings,
) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let base = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let mut roots = Vec::new();
    for entry in &settings.index_roots {
        let candidate = base
            .join(entry)
            .canonicalize()
            .unwrap_or_else(|_| base.join(entry));
        candidate
            .strip_prefix(&base)
            .map_err(|_| anyhow::anyhow!("indexRoots entry escapes project root: {}", entry))?;
        if !candidate.is_dir() {
            return Err(anyhow::anyhow!("indexRoots path does not exist: {}", entry));
        }
        roots.push(candidate.strip_prefix(&base).unwrap().to_path_buf());
    }
    Ok(roots)
}
