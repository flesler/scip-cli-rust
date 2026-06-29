pub mod analyze;
pub mod cache;
pub mod commands;
pub mod config;
pub mod debug;
pub mod discover;
pub mod indexing;
pub mod merge;
pub mod output;
pub mod paths;
pub mod project;
pub mod queries;
pub mod scip_tool;
pub mod scope;
pub mod session;
pub mod source;
pub mod sql;
pub mod symbols;
pub mod targets;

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
    fn test_symbols_extract_leaf_name_class() {
        let symbol = "scip-typescript npm sample-app 1.0 src/`helper.ts`/WidgetOptions#";
        let leaf = symbols::extract_leaf_name(symbol);
        assert_eq!(leaf, "WidgetOptions");
    }

    #[test]
    fn test_symbols_extract_leaf_name_method() {
        let symbol =
            "scip-typescript npm battler 1.0.0 src/`GameEngine.ts`/GameEngine#damageHero().";
        let leaf = symbols::extract_leaf_name(symbol);
        assert_eq!(leaf, "damageHero");
    }

    #[test]
    fn test_symbols_extract_leaf_name_getter() {
        let symbol = "scip-typescript npm battler 1.0.0 src/`GameEngine.ts`/GameEngine#`<get>aliveHeroes`().";
        let leaf = symbols::extract_leaf_name(symbol);
        assert_eq!(leaf, "aliveHeroes");
    }

    #[test]
    fn test_symbols_extract_leaf_name_constructor() {
        let symbol =
            "scip-typescript npm battler 1.0.0 src/`GameEngine.ts`/GameEngine#`<constructor>`().";
        let leaf = symbols::extract_leaf_name(symbol);
        assert_eq!(leaf, "<constructor>");
    }

    #[test]
    fn test_symbols_parse_qualified_name() {
        let name = "Widget.run";
        let (qualifiers, leaf) = symbols::parse_qualified_name(name);
        assert_eq!(qualifiers, vec!["Widget"]);
        assert_eq!(leaf, "run");
    }

    #[test]
    fn test_symbols_parse_qualified_name_single() {
        let name = "greet";
        let (qualifiers, leaf) = symbols::parse_qualified_name(name);
        assert_eq!(qualifiers, Vec::<&str>::new());
        assert_eq!(leaf, "greet");
    }

    #[test]
    fn test_symbols_infer_kind_function() {
        let symbol = "scip-typescript npm sample-app 1.0 src/`helper.ts`/greet().";
        let kind = symbols::infer_kind(symbol);
        assert_eq!(kind, symbols::SymbolKind::Function);
    }

    #[test]
    fn test_symbols_infer_kind_method() {
        let symbol =
            "scip-typescript npm battler 1.0.0 src/`GameEngine.ts`/GameEngine#damageHero().";
        let kind = symbols::infer_kind(symbol);
        assert_eq!(kind, symbols::SymbolKind::Method);
    }

    #[test]
    fn test_symbols_infer_kind_class() {
        let symbol = "scip-typescript npm sample-app 1.0 src/`helper.ts`/WidgetOptions#";
        let kind = symbols::infer_kind(symbol);
        assert_eq!(kind, symbols::SymbolKind::Class);
    }

    #[test]
    fn test_symbols_infer_kind_property() {
        let symbol = "scip-typescript npm sample-app 1.0 src/`helper.ts`/WidgetOptions#typeLiteral0:onVerbose.";
        let kind = symbols::infer_kind(symbol);
        assert_eq!(kind, symbols::SymbolKind::Property);
    }

    #[test]
    fn test_symbols_is_type_or_interface_symbol() {
        assert!(symbols::is_type_or_interface_symbol(
            "scip-typescript npm app 1.0 src/`t.ts`/Foo#"
        ));
        assert!(symbols::is_type_or_interface_symbol(
            "scip-typescript npm app 1.0 src/`t.ts`/FooProps#"
        ));
        assert!(symbols::is_type_or_interface_symbol(
            "scip-typescript npm app 1.0 src/`t.ts`/Opts#typeLiteral0:verbose."
        ));
        assert!(!symbols::is_type_or_interface_symbol(
            "scip-typescript npm app 1.0 src/`t.ts`/foo()."
        ));
        assert!(!symbols::is_type_or_interface_symbol(
            "scip-typescript npm app 1.0 src/`t.ts`/Foo#run()."
        ));
    }

    #[test]
    fn test_sql_escape_like() {
        let input = "test%value_";
        let escaped = sql::escape_like(input);
        assert_eq!(escaped, "test\\%value\\_");
    }

    #[test]
    fn test_sql_escape_like_no_special() {
        let input = "foobar";
        let escaped = sql::escape_like(input);
        assert_eq!(escaped, "foobar");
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
    fn test_project_detect_language_tsconfig() {
        let temp_dir = TempDir::new().unwrap();
        let project_dir = temp_dir.path();

        std::fs::write(project_dir.join("tsconfig.json"), "{}").unwrap();
        let lang = project::detect_language(project_dir);
        assert_eq!(lang, Some(project::Language::TypeScript));
    }

    #[test]
    fn test_project_detect_language_typescript_over_python() {
        let temp_dir = TempDir::new().unwrap();
        let project_dir = temp_dir.path();

        std::fs::write(project_dir.join("package.json"), "{}").unwrap();
        std::fs::write(project_dir.join("pyproject.toml"), "[project]").unwrap();
        let lang = project::detect_language(project_dir);
        assert_eq!(lang, Some(project::Language::TypeScript));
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
    fn test_config_load_project_config_with_values() {
        let temp_dir = TempDir::new().unwrap();
        let project_dir = temp_dir.path();

        std::fs::write(
            project_dir.join(".scip-cli.json"),
            r#"{"maxHeapMb": 12288, "indexRoots": ["packages/api"], "onlyIndexRoots": true}"#,
        )
        .unwrap();

        let config = config::load_project_config(project_dir);
        assert!(config.is_ok());
        let settings = config.unwrap();
        assert_eq!(settings.max_heap_mb, Some(12288));
        assert_eq!(settings.index_roots, vec!["packages/api"]);
        assert!(settings.only_index_roots);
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
    fn test_output_format_line_range_custom_separator() {
        let result = output::format_line_range(Some(0), Some(10), "_");
        assert_eq!(result, "1_11");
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

    #[test]
    fn test_queries_resolve_symbol_exact_match() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        sql::initialize_schema(&conn).unwrap();

        conn.execute(
            "INSERT INTO global_symbols (symbol, display_name) VALUES (?1, ?2)",
            rusqlite::params![
                "scip-typescript npm test 1.0 src/`test.ts`/myFunc().",
                "myFunc"
            ],
        )
        .unwrap();

        let results = queries::resolve_symbol(&conn, "myFunc", None, None, None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].2, Some("myFunc".to_string()));
    }

    #[test]
    fn test_queries_resolve_symbol_no_match() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        sql::initialize_schema(&conn).unwrap();

        let results = queries::resolve_symbol(&conn, "nonexistent", None, None, None).unwrap();
        assert_eq!(results.len(), 0);
    }

    #[test]
    fn test_queries_resolve_file_exact_match() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        sql::initialize_schema(&conn).unwrap();

        conn.execute(
            "INSERT INTO documents (relative_path) VALUES (?1)",
            rusqlite::params!["src/test.ts"],
        )
        .unwrap();

        let results = queries::resolve_file(&conn, "src/test.ts", None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], "src/test.ts");
    }

    #[test]
    fn test_queries_resolve_file_pattern_match() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        sql::initialize_schema(&conn).unwrap();

        conn.execute(
            "INSERT INTO documents (relative_path) VALUES (?1)",
            rusqlite::params!["src/test.ts"],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO documents (relative_path) VALUES (?1)",
            rusqlite::params!["src/other.ts"],
        )
        .unwrap();

        let results = queries::resolve_file(&conn, "test", None).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], "src/test.ts");
    }

    #[test]
    fn test_source_read_source_lines() {
        let temp_dir = TempDir::new().unwrap();
        let project_root = temp_dir.path();
        let test_file = project_root.join("test.ts");
        std::fs::write(&test_file, "line1\nline2\nline3\n").unwrap();

        let lines = source::read_source_lines(project_root, "test.ts", None, None).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "line1");
        assert_eq!(lines[1], "line2");
        assert_eq!(lines[2], "line3");
    }

    #[test]
    fn test_source_read_source_lines_range() {
        let temp_dir = TempDir::new().unwrap();
        let project_root = temp_dir.path();
        let test_file = project_root.join("test.ts");
        std::fs::write(&test_file, "line1\nline2\nline3\nline4\n").unwrap();

        let lines = source::read_source_lines(project_root, "test.ts", Some(1), Some(2)).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "line2");
        assert_eq!(lines[1], "line3");
    }

    #[test]
    fn test_source_read_source_lines_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let project_root = temp_dir.path();

        let result = source::read_source_lines(project_root, "nonexistent.ts", None, None);
        assert!(result.is_none());
    }
}
