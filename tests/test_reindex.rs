use scip_cli::commands::reindex::{apply_reindex_metadata, ReindexOptions};
use scip_cli::exclude::{load_persisted_exclude_globs, save_persisted_exclude_globs};
use scip_cli::project::Language;
use scip_cli::scope::{load_index_scope, save_index_scope};
use std::fs;

fn write_ts_project(root: &std::path::Path) {
    fs::write(root.join("package.json"), "{}").unwrap();
}

#[test]
fn test_reindex_preserves_persisted_scope() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    write_ts_project(&root);
    save_index_scope(&root, Some(&["packages/api".to_string()])).unwrap();

    apply_reindex_metadata(
        &root,
        Language::TypeScript,
        &ReindexOptions {
            path: vec![],
            exclude_groups: vec![],
            fresh: false,
        },
    )
    .unwrap();

    let scope = load_index_scope(&root).unwrap();
    assert_eq!(scope.paths, vec!["packages/api".to_string()]);
}

#[test]
fn test_fresh_reindex_clears_persisted_metadata() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    write_ts_project(&root);
    save_index_scope(&root, Some(&["packages/api".to_string()])).unwrap();
    save_persisted_exclude_globs(&root, Some(&["tests/**".to_string()])).unwrap();

    apply_reindex_metadata(
        &root,
        Language::TypeScript,
        &ReindexOptions {
            path: vec![],
            exclude_groups: vec![],
            fresh: true,
        },
    )
    .unwrap();

    assert!(load_index_scope(&root).is_none());
    assert!(load_persisted_exclude_globs(&root).is_empty());
}

#[test]
fn test_reindex_exclude_clears_persisted_exclude() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    write_ts_project(&root);
    save_persisted_exclude_globs(&root, Some(&["tests/**".to_string()])).unwrap();

    apply_reindex_metadata(
        &root,
        Language::TypeScript,
        &ReindexOptions {
            path: vec![],
            exclude_groups: vec![vec![]],
            fresh: false,
        },
    )
    .unwrap();

    assert!(load_persisted_exclude_globs(&root).is_empty());
}

#[test]
fn test_reindex_exclude_replaces_persisted_exclude() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    write_ts_project(&root);
    save_persisted_exclude_globs(&root, Some(&["tests/**".to_string()])).unwrap();

    apply_reindex_metadata(
        &root,
        Language::TypeScript,
        &ReindexOptions {
            path: vec![],
            exclude_groups: vec![vec!["**/*.spec.ts".to_string()]],
            fresh: false,
        },
    )
    .unwrap();

    assert_eq!(
        load_persisted_exclude_globs(&root),
        vec!["**/*.spec.ts".to_string()]
    );
}

#[test]
fn test_reindex_path_rejected_for_python() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("pyproject.toml"), "[project]\nname = 'x'\n").unwrap();

    let err = apply_reindex_metadata(
        &root,
        Language::Python,
        &ReindexOptions {
            path: vec!["src".to_string()],
            exclude_groups: vec![],
            fresh: false,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("--path"));
}

#[test]
fn test_reindex_rejects_empty_path() {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().join("proj");
    fs::create_dir_all(&root).unwrap();
    write_ts_project(&root);

    let err = apply_reindex_metadata(
        &root,
        Language::TypeScript,
        &ReindexOptions {
            path: vec!["".to_string()],
            exclude_groups: vec![],
            fresh: false,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("invalid or empty --path"));
    assert!(load_index_scope(&root).is_none());
}
