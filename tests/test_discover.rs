use scip_cli::discover::{discover_typescript_projects, should_index_root_alongside_projects};
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn write_file(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn test_single_package_repo() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("package.json"), "{}");
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );
    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(projects, vec![PathBuf::from(".")]);
}

#[test]
fn test_npm_workspaces() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(
        &tmp_dir.path().join("package.json"),
        r#"{"workspaces": ["packages/*"]}"#,
    );
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("packages/api/tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("packages/web/tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(
        projects,
        vec![PathBuf::from("packages/api"), PathBuf::from("packages/web")]
    );
}

#[test]
fn test_broad_root_tsconfig_includes_repo_root() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(
        &tmp_dir.path().join("package.json"),
        r#"{"workspaces": ["packages/*"]}"#,
    );
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["packages/**/*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("packages/api/tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(
        projects,
        vec![PathBuf::from("."), PathBuf::from("packages/api")]
    );
}

#[test]
fn test_nested_workspace_prefers_child() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("package.json"), "{}");
    write_file(
        &tmp_dir.path().join("packages/nested/tsconfig.json"),
        r#"{"include": ["**/*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("packages/nested/child/tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(projects, vec![PathBuf::from("packages/nested/child")]);
}

#[test]
fn test_finds_nested_service_style_project() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("package.json"), "{}");
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("services/api/tsconfig.json"),
        r#"{"include": ["**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert!(projects.contains(&PathBuf::from("services/api")));
}

#[test]
fn test_skips_node_modules_tsconfig() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("package.json"), "{}");
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );
    write_file(
        &tmp_dir.path().join("node_modules/pkg/tsconfig.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(projects, vec![PathBuf::from(".")]);
}

#[test]
fn test_tsconfig_variant_with_include() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("package.json"), "{}");
    write_file(
        &tmp_dir.path().join("apps/api/tsconfig.build.json"),
        r#"{"include": ["src/**/*.ts"]}"#,
    );

    let projects = discover_typescript_projects(tmp_dir.path());
    assert_eq!(projects, vec![PathBuf::from("apps/api")]);
}

#[test]
fn test_narrow_root_tsconfig_is_skipped() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["*.ts", "types"]}"#,
    );
    let projects = vec![PathBuf::from("packages/api")];
    assert!(!should_index_root_alongside_projects(
        tmp_dir.path(),
        &projects
    ));
}

#[test]
fn test_broad_root_tsconfig_is_included() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(
        &tmp_dir.path().join("tsconfig.json"),
        r#"{"include": ["packages/**/*.ts"]}"#,
    );
    let projects = vec![PathBuf::from("packages/api")];
    assert!(should_index_root_alongside_projects(
        tmp_dir.path(),
        &projects
    ));
}

#[test]
fn test_empty_include_is_not_broad() {
    let tmp_dir = TempDir::new().unwrap();
    write_file(&tmp_dir.path().join("tsconfig.json"), r#"{"include": []}"#);
    let projects = vec![PathBuf::from("packages/api")];
    assert!(!should_index_root_alongside_projects(
        tmp_dir.path(),
        &projects
    ));
}
