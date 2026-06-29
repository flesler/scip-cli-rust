# Migration Problems

## Rust API Limitations

### 1. `regex` crate doesn't support lookbehind assertions
- **Problem**: Python's `_leaf_appears_on_line` uses regex pattern `(?<![\w$`]){re.escape(leaf)}(?![\w$`])` with negative lookbehind/lookahead
- **Impact**: Rust's `regex` crate explicitly doesn't support lookbehind (`(?<!...)`) due to performance guarantees
- **Time Lost**: ~15 min
- **Workaround**: Manually implemented word boundary checks by iterating through matches and checking characters before/after each position

### 2. `reqwest::blocking::Response` has no `into_reader()` method
- **Problem**: Wrote `response.into_reader().read_to_end(&mut data)?` but the method doesn't exist
- **Impact**: Had to check reqwest docs and discover `.bytes()` is the correct API
- **Time Lost**: ~2 min
- **Workaround**: Changed to `response.bytes()?` which returns `Bytes` directly

### 3. Rust enums don't auto-implement `Display` or `Debug`
- **Problem**: Tried to use `lang.to_string()` and `{:?}` formatting on custom enums
- **Impact**: Compilation errors for every enum that needs string representation
- **Time Lost**: ~5 min across multiple files
- **Workaround**: Either implement the traits manually or use existing `as_str()` methods

### 4. `HashMap::new()` is not const
- **Problem**: `static RESOLVED_PATHS: Mutex<HashMap<...>> = Mutex::new(HashMap::new())` failed to compile
- **Impact**: Static initialization requires const expressions
- **Time Lost**: ~3 min
- **Workaround**: Wrapped in `LazyLock::new(|| ...)` for thread-safe lazy initialization

## Type System Surprises

### 5. `?` operator precedence with references
- **Problem**: `*s?` means `*(s?)` not `(*s)?` — the `?` binds tighter than dereference
- **Impact**: Confusing compiler errors when working with `&Option<T>`
- **Time Lost**: ~2 min
- **Workaround**: Use explicit parentheses: `(*opt)?`

### 6. Temporary values dropped while borrowed
- **Problem**: `params.push(&(limit * 5) as &dyn ToSql)` created temporary `i64` that was dropped immediately
- **Impact**: Lifetime errors in SQL parameter building
- **Time Lost**: ~5 min, affected 8+ locations
- **Workaround**: Bind computed values to variables first: `let val = (limit * 5) as i64; params.push(&val as ...)`

### 7. Closure lifetime bounds in trait objects
- **Problem**: `Box<dyn Fn(&Connection, usize) -> Vec<String>>` rejected closures that captured `&str` references
- **Impact**: Couldn't build check functions that referenced file paths
- **Time Lost**: ~4 min
- **Workaround**: Added lifetime parameter: `Box<dyn Fn(...) -> ... + 'a>` and `Check<'a>`

### 8. `to_string_lossy()` returns temporary `Cow<str>`
- **Problem**: `vec!["...", path.to_string_lossy().as_ref()]` — the `Cow` is dropped before the vec is used
- **Impact**: Borrow checker errors when building command arguments
- **Time Lost**: ~2 min
- **Workaround**: Bind to variable first: `let s = path.to_string_lossy(); vec!["...", s.as_ref()]`

## Python vs Rust Behavior Differences

### 9. Python's `resolve_analyze_target` is more complex than file extension checking
- **Problem**: Initially implemented `analyze_target` as "if ends with `.ts` then file, else symbol"
- **Impact**: `analyze Widget` ran symbol checks instead of file checks (Python resolves "Widget" to `src/widget.ts`)
- **Time Lost**: ~10 min
- **Root Cause**: Python uses `resolve_file()` to check if a name matches an indexed file, not just extension matching
- **Workaround**: Implemented full `resolve_analyze_target()` with filesystem and database lookups

### 10. Python's `resolve_symbol` fallback containment check is backwards from what you'd expect
- **Problem**: Rust checked `search_name.contains(sym_leaf)` but Python checks `sym_leaf.contains(search_name)`
- **Impact**: `deps io` found no results in Rust but worked in Python
- **Time Lost**: ~10 min
- **Root Cause**: Python's fallback logic: "does the symbol name contain the search term?" not "does the search term contain the symbol name?"
- **Workaround**: Reversed the containment check

### 11. Python doesn't show prefices for bottlenecks/hotspots/coupling sections
- **Problem**: Rust showed "Files with high change frequency" preface for Hotspots, Python didn't
- **Impact**: Output mismatch in parity tests
- **Time Lost**: ~5 min
- **Root Cause**: Python's `FALSE_POSITIVE_PREFACES` dict only has entries for dead_exports, unreferenced, same_file_only, stale_types, cycles, dead_in_file, unreferenced_in_file — not for low-priority sections
- **Workaround**: Removed prefices from Rust's low-priority sections

### 12. Budget sharing between project and file checks
- **Problem**: Python creates one `RowBudget` and passes it through both project and file checks; Rust created separate budgets
- **Impact**: Rust showed more sections than Python when budget should have been exhausted
- **Time Lost**: ~8 min
- **Root Cause**: `file::run_all` didn't accept a budget parameter, always created its own
- **Workaround**: Added `budget: Option<&mut RowBudget>` parameter to `file::run_all` and shared budget from `analyze_target`

### 13. Directory targets need file listing and per-file checks
- **Problem**: Rust's `analyze_target` for directories only ran project-level checks
- **Impact**: Missing "Files in {scope}" section and per-file analysis
- **Time Lost**: ~5 min
- **Root Cause**: Python's `_dir_sections` lists files, adds summary section, then runs file checks for each
- **Workaround**: Added file listing, summary section, and per-file `file::run_all` calls

## Unexpected Edge Cases

### 14. `strip_prefix` can return empty path
- **Problem**: `discover_typescript_projects` returned both `""` and `"."` for root directory
- **Impact**: scip-typescript failed with "no files got indexed" for empty string project
- **Time Lost**: ~15 min (required debug output to trace)
- **Root Cause**: `Path::strip_prefix` returns empty path when stripping the entire path
- **Workaround**: Check `if path.as_os_str().is_empty() { PathBuf::from(".") } else { path }`

### 15. Directory walk filter excluded root when it starts with `.`
- **Problem**: `filter_entry` checked `!name.starts_with('.')` which excluded test temp directories like `.tmpqCWLVK`
- **Impact**: Tests couldn't create temp directories
- **Time Lost**: ~10 min
- **Root Cause**: Filter to skip hidden directories must exempt the root itself
- **Workaround**: Added `if e.path() == root { return true; }` before the hidden check

### 16. tsconfig `include` can be string or array
- **Problem**: Rust only handled `"include": ["pattern"]` but not `"include": "pattern"`
- **Impact**: Some tsconfig.json files weren't parsed correctly
- **Time Lost**: ~2 min
- **Root Cause**: TypeScript allows both formats
- **Workaround**: Added `if let Some(s) = include.as_str() { vec![s] }` branch

### 17. `dedupe_nested` logic was inverted
- **Problem**: Filtered out descendants, keeping ancestors. Python keeps descendants (more specific)
- **Impact**: Wrong projects selected when nested tsconfigs exist
- **Time Lost**: ~5 min
- **Root Cause**: "Drop ancestor when descendant exists" means filter out `candidate` if any `other` starts with `candidate`
- **Workaround**: Changed `candidate.starts_with(other)` to `other.starts_with(candidate)`

## Static/Const Limitations

### 18. `Vec` cannot be created in static context
- **Problem**: `static CASES: &[Case] = &[Case { args: vec![...], ... }]` failed because `vec![]` is not const
- **Impact**: Couldn't define test cases as static
- **Time Lost**: ~3 min
- **Workaround**: Changed to `fn parity_cases() -> Vec<Case>` that returns a new Vec each call

### 19. Python's `FILE_EDGES_SQL` is an f-string, Rust's is a const
- **Problem**: Python includes `cycle_runtime_edge_sql()` filter at definition time via f-string interpolation
- **Impact**: Rust found more cycles than Python (including type-only edges)
- **Time Lost**: ~10 min
- **Workaround**: Added filter at query construction time: `AND {}` with `cycle_runtime_edge_sql("gs.symbol")`

### 20. `String::as_str()` vs unstable `str::as_str()`
- **Problem**: `args.iter().map(|s| s.as_str())` triggered unstable feature `str_as_str`
- **Impact**: Compilation error on stable Rust
- **Time Lost**: ~2 min
- **Workaround**: Changed to `|s| &**s` (explicit deref) or `s.as_ref()`

## Miscellaneous

### 21. `Option::map` consumes the Option
- **Problem**: `budget.map(|b| b.remaining)` consumed `budget`, then tried to use it again
- **Impact**: "use of moved value" error
- **Time Lost**: ~2 min
- **Workaround**: Use `budget.as_ref().map(|b| b.remaining)` to borrow instead of move

### 22. Module symbols (`.../`) shouldn't appear in user output
- **Problem**: `symbols` command output file/module-level symbols ending with `/`
- **Impact**: Cluttered output with implementation details
- **Time Lost**: ~3 min
- **Root Cause**: Python explicitly filters `symbol_str.endswith("/")` but Rust didn't
- **Workaround**: Added `if symbol.ends_with('/') { continue; }` in output loop

### 23. Source lines need explicit newline joining
- **Problem**: `lines.join("")` concatenated without newlines, producing single-line output
- **Impact**: Code display was unreadable
- **Time Lost**: ~2 min
- **Root Cause**: `read_source_lines` returns lines without trailing newlines
- **Workaround**: Changed to `lines.join("\n")`

### 24. `anyhow::bail!` adds "Error:" prefix
- **Problem**: Rust `code` command output "Error: No symbols found" via `anyhow::bail!`, Python just prints the message
- **Impact**: stderr mismatch in parity tests
- **Time Lost**: ~2 min
- **Workaround**: Use `std::process::exit(1)` after printing the message instead of `bail!`

### 25. Duplicate `Section` struct definitions
- **Problem**: Both `analyze/mod.rs` and `analyze/common.rs` defined `pub struct Section`
- **Impact**: Type mismatch when extending `Vec<Section>`
- **Time Lost**: ~3 min
- **Workaround**: Removed duplicate in `mod.rs`, added `pub use common::Section;`

### 26. `RowBudget` type duplication
- **Problem**: Defined `RowBudget` in both `analyze/mod.rs` and `analyze/sections.rs`
- **Impact**: "expected `sections::RowBudget`, found `analyze::RowBudget`" error
- **Time Lost**: ~3 min
- **Workaround**: Removed duplicate in `mod.rs`, added `pub use sections::RowBudget;`
