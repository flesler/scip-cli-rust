use scip_cli::exclude::{load_persisted_exclude_globs, save_persisted_exclude_globs};
use scip_cli::metadata::{
    apply_metadata_updates, load_metadata, metadata_path, save_metadata, IndexMetadata,
    MetadataUpdate, METADATA_FILENAME,
};
use scip_cli::scope::{load_index_scope, save_index_scope};
use std::fs;

#[test]
fn test_save_and_load_round_trip() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_metadata(
        tmp.path(),
        &IndexMetadata {
            scope_paths: Some(vec!["packages/api".to_string()]),
            exclude_globs: Some(vec!["**/*.test.ts".to_string()]),
        },
    )
    .unwrap();
    let metadata = load_metadata(tmp.path());
    assert_eq!(
        metadata,
        IndexMetadata {
            scope_paths: Some(vec!["packages/api".to_string()]),
            exclude_globs: Some(vec!["**/*.test.ts".to_string()]),
        }
    );
    let data: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(metadata_path(tmp.path())).unwrap()).unwrap();
    assert_eq!(
        data,
        serde_json::json!({
            "scope": { "paths": ["packages/api"] },
            "exclude": { "globs": ["**/*.test.ts"] }
        })
    );
}

#[test]
fn test_empty_metadata_deletes_file() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_index_scope(tmp.path(), Some(&["packages/api".to_string()])).unwrap();
    save_metadata(tmp.path(), &IndexMetadata::default()).unwrap();
    assert!(!metadata_path(tmp.path()).is_file());
}

#[test]
fn test_apply_metadata_updates_preserves_unchanged_slices() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_index_scope(tmp.path(), Some(&["packages/api".to_string()])).unwrap();
    save_persisted_exclude_globs(tmp.path(), Some(&["tests/**".to_string()])).unwrap();

    apply_metadata_updates(
        tmp.path(),
        false,
        MetadataUpdate::Unset,
        MetadataUpdate::Set(vec!["**/*.spec.ts".to_string()]),
    )
    .unwrap();

    let scope = load_index_scope(tmp.path()).unwrap();
    assert_eq!(scope.paths, vec!["packages/api".to_string()]);
    assert_eq!(
        load_persisted_exclude_globs(tmp.path()),
        vec!["**/*.spec.ts".to_string()]
    );
}

#[test]
fn test_fresh_clears_metadata() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_index_scope(tmp.path(), Some(&["packages/api".to_string()])).unwrap();
    save_persisted_exclude_globs(tmp.path(), Some(&["tests/**".to_string()])).unwrap();

    apply_metadata_updates(
        tmp.path(),
        true,
        MetadataUpdate::Unset,
        MetadataUpdate::Unset,
    )
    .unwrap();

    assert!(load_index_scope(tmp.path()).is_none());
    assert!(load_persisted_exclude_globs(tmp.path()).is_empty());
    assert!(!metadata_path(tmp.path()).is_file());
}

#[test]
fn test_fresh_with_exclude_only() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_index_scope(tmp.path(), Some(&["packages/api".to_string()])).unwrap();

    apply_metadata_updates(
        tmp.path(),
        true,
        MetadataUpdate::Unset,
        MetadataUpdate::Set(vec!["tests/**".to_string()]),
    )
    .unwrap();

    assert!(load_index_scope(tmp.path()).is_none());
    assert_eq!(
        load_persisted_exclude_globs(tmp.path()),
        vec!["tests/**".to_string()]
    );
}

#[test]
fn test_bare_exclude_clears_slice() {
    let tmp = tempfile::TempDir::new().unwrap();
    save_index_scope(tmp.path(), Some(&["packages/api".to_string()])).unwrap();
    save_persisted_exclude_globs(tmp.path(), Some(&["tests/**".to_string()])).unwrap();

    apply_metadata_updates(
        tmp.path(),
        false,
        MetadataUpdate::Unset,
        MetadataUpdate::Set(vec![]),
    )
    .unwrap();

    let scope = load_index_scope(tmp.path()).unwrap();
    assert_eq!(scope.paths, vec!["packages/api".to_string()]);
    assert!(load_persisted_exclude_globs(tmp.path()).is_empty());
    assert!(metadata_path(tmp.path())
        .to_string_lossy()
        .contains(METADATA_FILENAME));
}
