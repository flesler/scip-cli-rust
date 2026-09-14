use scip_cli::exclude::{
    path_matches_any_glob, path_matches_glob, resolve_exclude_globs, save_persisted_exclude_globs,
};
use std::fs;
use tempfile::TempDir;

#[test]
fn test_basename_pattern() {
    assert!(path_matches_glob("src/foo.test.ts", "*.test.ts"));
    assert!(!path_matches_glob("src/foo.ts", "*.test.ts"));
}

#[test]
fn test_recursive_directory() {
    assert!(path_matches_glob(
        "src/__tests__/fixtureOnly.spec.ts",
        "**/__tests__/**"
    ));
    assert!(!path_matches_glob("src/helper.ts", "**/__tests__/**"));
}

#[test]
fn test_full_path_pattern() {
    assert!(path_matches_glob("tests/unit/a.ts", "tests/**"));
    assert!(!path_matches_glob("src/tests/unit/a.ts", "tests/**"));
}

#[test]
fn test_any_glob() {
    let patterns = vec!["**/*.spec.ts".to_string(), "**/*.test.ts".to_string()];
    assert!(path_matches_any_glob("src/widget.spec.ts", &patterns));
    assert!(!path_matches_any_glob("src/widget.ts", &patterns));
}

#[test]
fn test_merges_config_and_persisted() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join(".scip-cli.json"),
        r#"{"excludeGlobs": ["**/*.test.ts"]}"#,
    )
    .unwrap();
    save_persisted_exclude_globs(tmp.path(), Some(&["**/__tests__/**".to_string()])).unwrap();
    let globs = resolve_exclude_globs(tmp.path()).unwrap();
    assert_eq!(
        globs,
        vec!["**/*.test.ts".to_string(), "**/__tests__/**".to_string()]
    );
}
