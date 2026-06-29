//! Test helpers and utilities

use std::path::PathBuf;
use tempfile::TempDir;

/// Create a temporary directory with a sample TypeScript project
pub fn create_sample_project() -> (TempDir, PathBuf) {
    let temp_dir = TempDir::new().unwrap();
    let project_dir = temp_dir.path().to_path_buf();
    
    // Create a minimal TypeScript project structure
    std::fs::create_dir_all(project_dir.join("src")).unwrap();
    
    // Create package.json
    std::fs::write(
        project_dir.join("package.json"),
        r#"{
  "name": "test-project",
  "version": "1.0.0"
}"#,
    )
    .unwrap();
    
    // Create tsconfig.json
    std::fs::write(
        project_dir.join("tsconfig.json"),
        r#"{
  "compilerOptions": {
    "target": "ES2020",
    "module": "commonjs",
    "strict": true
  },
  "include": ["src/**/*"]
}"#,
    )
    .unwrap();
    
    // Create a sample TypeScript file
    std::fs::write(
        project_dir.join("src/index.ts"),
        r#"export function hello(): string {
  return "Hello, world!";
}

export class Calculator {
  add(a: number, b: number): number {
    return a + b;
  }
}
"#,
    )
    .unwrap();
    
    (temp_dir, project_dir)
}

/// Create a temporary database for testing
pub fn create_test_db() -> (TempDir, PathBuf) {
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test.db");
    
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    crate::sql::initialize_schema(&conn).unwrap();
    conn.close().unwrap();
    
    (temp_dir, db_path)
}
