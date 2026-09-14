use scip_cli::config::{load_project_config, resolve_index_roots};
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

#[test]
fn test_defaults_when_missing() {
    let tmp_dir = TempDir::new().unwrap();
    let settings = load_project_config(tmp_dir.path()).unwrap();
    assert!(settings.max_heap_mb.is_none());
    assert!(settings.index_roots.is_empty());
    assert!(!settings.only_index_roots);
    assert!(settings.exclude_globs.is_empty());
}

#[test]
fn test_rejects_non_positive_heap() {
    let tmp_dir = TempDir::new().unwrap();
    let config_path = tmp_dir.path().join(".scip-cli.json");
    fs::write(&config_path, r#"{"maxHeapMb": 0}"#).unwrap();
    let result = load_project_config(tmp_dir.path());
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("maxHeapMb"));
}

#[test]
fn test_rejects_boolean_heap() {
    let tmp_dir = TempDir::new().unwrap();
    let config_path = tmp_dir.path().join(".scip-cli.json");
    fs::write(&config_path, r#"{"maxHeapMb": true}"#).unwrap();
    let result = load_project_config(tmp_dir.path());
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("maxHeapMb"));
}

#[test]
fn test_reads_values() {
    let tmp_dir = TempDir::new().unwrap();
    let config_path = tmp_dir.path().join(".scip-cli.json");
    let config_content = r#"{
        "maxHeapMb": 12288,
        "indexRoots": ["packages/api"],
        "onlyIndexRoots": true
    }"#;
    fs::write(&config_path, config_content).unwrap();

    let settings = load_project_config(tmp_dir.path()).unwrap();
    assert_eq!(settings.max_heap_mb, Some(12288));
    assert_eq!(settings.index_roots, vec!["packages/api".to_string()]);
    assert!(settings.only_index_roots);
}

#[test]
fn test_resolves_relative_paths() {
    let tmp_dir = TempDir::new().unwrap();
    let api_dir = tmp_dir.path().join("packages").join("api");
    fs::create_dir_all(&api_dir).unwrap();

    let mut settings = load_project_config(tmp_dir.path()).unwrap();
    settings.index_roots = vec!["packages/api".to_string()];
    let roots = resolve_index_roots(tmp_dir.path(), &settings).unwrap();
    assert_eq!(roots, vec![PathBuf::from("packages/api")]);
}

#[test]
fn test_rejects_missing_path() {
    let tmp_dir = TempDir::new().unwrap();
    let mut settings = load_project_config(tmp_dir.path()).unwrap();
    settings.index_roots = vec!["missing".to_string()];
    let result = resolve_index_roots(tmp_dir.path(), &settings);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("does not exist"));
}
