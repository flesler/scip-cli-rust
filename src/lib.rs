pub mod symbols;
pub mod sql;
pub mod debug;
pub mod paths;
pub mod project;
pub mod config;
pub mod output;
pub mod scope;
pub mod targets;
pub mod source;
pub mod cache;
pub mod discover;
pub mod queries;
pub mod scip_tool;
pub mod merge;
pub mod indexing;
pub mod session;
pub mod analyze;
pub mod commands;

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_symbols_extract_leaf_name() {
        let symbol = "scip-typescript npm sample-app 1.0 src/`helper.ts`/greet().";
        let leaf = symbols::extract_leaf_name(symbol);
        assert_eq!(leaf, "greet");
    }

    #[test]
    fn test_symbols_parse_qualified_name() {
        let name = "Widget.run";
        let (qualifiers, leaf) = symbols::parse_qualified_name(name);
        assert_eq!(qualifiers, vec!["Widget"]);
        assert_eq!(leaf, "run");
    }

    #[test]
    fn test_sql_escape_like() {
        let input = "test%value_";
        let escaped = sql::escape_like(input);
        assert_eq!(escaped, "test\\%value\\_");
    }

    #[test]
    fn test_paths_normalize_path_scope() {
        let path_str = "src/test.ts";
        let project_root = std::path::Path::new("/project");
        let result = paths::normalize_path_scope(Some(path_str), project_root);
        assert!(result.is_ok());
    }

    #[test]
    fn test_project_detect_language() {
        let temp_dir = TempDir::new().unwrap();
        let project_dir = temp_dir.path();

        // Test TypeScript detection
        std::fs::write(project_dir.join("package.json"), "{}").unwrap();
        let lang = project::detect_language(project_dir);
        assert_eq!(lang, Some(project::Language::TypeScript));

        // Clean up
        std::fs::remove_file(project_dir.join("package.json")).unwrap();

        // Test Python detection
        std::fs::write(project_dir.join("pyproject.toml"), "[project]").unwrap();
        let lang = project::detect_language(project_dir);
        assert_eq!(lang, Some(project::Language::Python));
    }

    #[test]
    fn test_config_load_project_config() {
        let temp_dir = TempDir::new().unwrap();
        let project_dir = temp_dir.path();

        // Test default config when file doesn't exist
        let config = config::load_project_config(project_dir);
        assert!(config.is_ok());
        let settings = config.unwrap();
        assert_eq!(settings.max_heap_mb, None);
        assert_eq!(settings.index_roots, Vec::<String>::new());
        assert!(!settings.only_index_roots);
    }

    #[test]
    fn test_output_format_line_range() {
        let result = output::format_line_range(Some(10), Some(20), "-");
        assert_eq!(result, "11-21");

        let result = output::format_line_range(Some(5), None, "-");
        assert_eq!(result, "6-?");

        let result = output::format_line_range(None, None, "-");
        assert_eq!(result, "??");
    }

    #[test]
    fn test_sql_initialize_schema() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let result = sql::initialize_schema(&conn);
        assert!(result.is_ok());

        // Verify tables exist
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();

        assert!(tables.contains(&"documents".to_string()));
        assert!(tables.contains(&"global_symbols".to_string()));
        assert!(tables.contains(&"chunks".to_string()));
        assert!(tables.contains(&"mentions".to_string()));
    }
}
