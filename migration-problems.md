# Migration Problems

**Only** unexpected walls: things that blindsided us, burned time, and weren't obvious from reading the Python source. Not a TODO, not a fix list, not "we forgot to port X."

---

## Rust stdlib / ecosystem ≠ Python intuition

### 1. `regex` crate has no lookbehind
Python: `(?<![\w$`]){leaf}(?![\w$`])`. Rust `regex` rejects `(?<!...)` by design. Had to hand-roll word-boundary checks.

### 2. `reqwest::blocking::Response` has no `into_reader()`
Wrote `into_reader().read_to_end()` from habit; API is `.bytes()`.

### 3. `anyhow::bail!` prefixes `"Error: "`
Python prints the message bare. Parity tests caught it — can't use `bail!` for user-facing CLI errors.

### 4. `HashMap::new()` is not `const`
`static X: Mutex<HashMap<...>> = Mutex::new(HashMap::new())` won't compile. Need `LazyLock` / `OnceLock`.

### 5. Custom enums don't get `Display` / `Debug` for free
Python enums stringify casually; Rust needs explicit impls or `as_str()`.

### 6. `str::as_str()` is unstable; `&str` has no `as_str()`
`args.iter().map(|s| s.as_str())` fails on stable. Use `&**s` or `.as_ref()`.

---

## Borrow checker / type system traps

### 7. `*opt?` binds as `*(opt?)`, not `(*opt)?`
Compiler error on `&Option<T>` deref looked like a type bug; needed parentheses.

### 8. Temporaries die while still borrowed
`params.push(&(limit * 5) as &dyn ToSql)` — the `i64` is dropped before SQLite runs the query. Hit 8+ call sites.

### 9. `to_string_lossy()` returns a temporary `Cow<str>`
`vec![path.to_string_lossy().as_ref()]` — Cow dropped before `Command` runs.

### 10. `Option::map` moves the Option
`budget.map(|b| b.remaining)` then reuse `budget` → "use of moved value". Need `.as_ref().map(...)`.

### 11. `Box<dyn Fn(...)>` needs explicit lifetimes for captured `&str`
Closures capturing file-path slices wouldn't coerce without `+ 'a` on the trait object.

### 12. `Vec` / `format!` can't live in `static` test tables
`static CASES: &[Case] = &[Case { args: vec![...] }]` and `vec!["search", &format!(...)]` both fail — not const, not `'static`. Need `fn parity_cases() -> Vec<Case>` and string literals.

---

## Strings: Python is Unicode-aware, Rust `str` is bytes

### 13. `&s[..n]` slices by **byte**, not character
`format_def_body` truncated at `max_chars` and panicked on multi-byte UTF-8. Python `s[:n]` is code-point safe.

### 14. `line.as_bytes()[i] as char` is not a character
`leaf_appears_on_line` word-boundary check was wrong for non-ASCII. Bytes are not Unicode scalars.

---

## Python semantics that don't translate literally

### 15. `resolve_symbol` fallback containment is reversed from naïve reading
Intuition: `search.contains(symbol)`. Python: `symbol.contains(search)` — `deps io` silently returned nothing until we read the source.

### 16. `resolve_analyze_target` is not "has extension → file"
`analyze Widget` resolves to `src/widget.ts` via DB/filesystem lookup, not `.ts` suffix heuristics.

### 17. Python builds SQL with f-strings at import time; Rust uses `const` strings
`FILE_EDGES_SQL` embeds `cycle_runtime_edge_sql()` in Python. Rust `const` can't — forgot the filter, found extra cycles in parity.

### 18. `readlines()`-style output needs explicit `\n` between lines
Rust `lines()` strips newlines; `join("")` produced one long line. Easy to miss when porting `"\n".join(lines)`.

---

## Path / filesystem surprises

### 19. `Path::strip_prefix` can yield an empty path
Root tsconfig project became `""` instead of `"."` — scip-typescript indexed zero files. Silent failure until debug logging.

### 20. Index cache is under `$HOME`, not the project tree
Python `get_cache_dir()` resolves `~/.cache/scip-cli/projects/<slug>` from the canonical project root. Copying a fixture to a new directory does **not** isolate indexes — cross-language parity tests need per-session `HOME` override or you read/write the same global cache.

---

## Test harness: pytest patterns don't exist in Rust

### 21. No session-scoped fixture — one-shot setup is `OnceLock` + lazy init
Python `conftest.py` indexes the fixture once per session (`indexed_fixture` + `tmp_path_factory`). Rust integration tests have no equivalent; need manual `static` + lazy init.

### 22. No `pytest.skip()` on stable Rust
Python skips cleanly when `npx` is missing. Rust has no built-in skip — early `return` passes vacuously or the test fails.

### 23. `skill` stdout can't be parity-compared Python vs Rust
Rust emits sed-adapted `SKILL.md`; Python emits upstream text. Cross-test can only assert exit 0 + non-empty output, not byte-identical stdout.

---

## JSON / config shape (not Rust-specific, easy to assume wrong)

### 24. tsconfig `"include"` can be a string or an array
Handled only the array branch first; single-string form exists in the wild.
