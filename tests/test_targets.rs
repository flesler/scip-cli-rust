use scip_cli::targets::looks_like_file_target;

#[test]
fn test_qualified_symbol_is_not_file() {
    assert!(!looks_like_file_target("Transcriber.getMatch"));
    assert!(!looks_like_file_target("Widget.run"));
}

#[test]
fn test_source_extensions_are_files() {
    assert!(looks_like_file_target("helper.ts"));
    assert!(looks_like_file_target("index.tsx"));
    assert!(looks_like_file_target("module.py"));
    assert!(looks_like_file_target("main.go"));
    assert!(looks_like_file_target("lib.rs"));
}

#[test]
fn test_paths_are_files() {
    assert!(looks_like_file_target("src/util/transcriber/index.ts"));
}
