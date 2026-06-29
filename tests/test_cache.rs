use scip_cli::cache::{get_cache_dir, index_db_path, project_cache_slug, promote_next_index, find_db};
use scip_cli::scope::save_index_scope;
use std::fs;
use tempfile::TempDir;

#[test]
fn test_slug_is_human_readable() {
    let tmp_dir = TempDir::new().unwrap();
    let cache = get_cache_dir(tmp_dir.path());
    assert_eq!(cache.parent().unwrap().file_name().unwrap(), "projects");
    let slug = cache.file_name().unwrap().to_str().unwrap();
    assert!(slug.contains('-'));
    let project_slug = project_cache_slug(tmp_dir.path());
    let slug_hash = project_slug.split('-').last().unwrap();
    assert!(slug.ends_with(slug_hash));
}

#[test]
fn test_same_dir_for_index_roots_and_scope() {
    let tmp_dir = TempDir::new().unwrap();
    let default = get_cache_dir(tmp_dir.path());
    
    // Create config with indexRoots
    let config_path = tmp_dir.path().join(".scip-cli.json");
    fs::write(&config_path, r#"{"indexRoots": ["packages/api"]}"#).unwrap();
    assert_eq!(get_cache_dir(tmp_dir.path()), default);
    
    // Save scope
    save_index_scope(tmp_dir.path(), Some(&["packages/api".to_string()])).unwrap();
    assert_eq!(get_cache_dir(tmp_dir.path()), default);
}

#[test]
fn test_monorepo_slug_uses_basename() {
    let tmp_dir = TempDir::new().unwrap();
    let repo = tmp_dir.path().join("Code").join("my-monorepo");
    fs::create_dir_all(&repo).unwrap();
    let slug = project_cache_slug(&repo);
    assert!(slug.starts_with("my-monorepo-"));
}

#[test]
fn test_find_db_returns_existing_index() {
    let tmp_dir = TempDir::new().unwrap();
    let cache_dir = get_cache_dir(tmp_dir.path());
    fs::create_dir_all(&cache_dir).unwrap();
    
    let index_path = cache_dir.join("index.db");
    fs::write(&index_path, "x").unwrap();
    
    save_index_scope(tmp_dir.path(), Some(&["packages/api".to_string()])).unwrap();
    
    let found = find_db(Some(tmp_dir.path()));
    assert_eq!(found, Some(index_path));
}

#[test]
fn test_promote_next_index() {
    let tmp_dir = TempDir::new().unwrap();
    let cache_dir = get_cache_dir(tmp_dir.path());
    fs::create_dir_all(&cache_dir).unwrap();
    
    let live_db = cache_dir.join("index.db");
    let next_db = index_db_path(&cache_dir, true);
    
    fs::write(&live_db, "live").unwrap();
    fs::write(&next_db, "next").unwrap();
    
    promote_next_index(&cache_dir).unwrap();
    
    assert_eq!(fs::read_to_string(&live_db).unwrap(), "next");
    assert!(!next_db.exists());
}
