# scip-cli (Rust)

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

Rust implementation of [scip-cli](https://github.com/flesler/scip-cli) — fast code intelligence via SCIP indexes for TypeScript/JavaScript, Python, Go, and Rust.

Feature and CLI output parity with upstream **scip-cli 2.5.0** (Python reference). Cross-language integration tests compare stdout/stderr/exit codes against `scip-cli` on PATH.

## Why

AI agents waste tokens on grep and file scanning. scip-cli gives precise, type-aware navigation in milliseconds — and `analyze` surfaces dead code, cycles, and coupling from the SCIP index.

## Installation

**From source** (development):

```bash
cargo install --path .
scip-cli --version   # must show 2.5.0
```

**Prerequisites:** Node.js (`npx`) for TypeScript/Python indexers; Go toolchain for Go projects; Rust toolchain for Rust projects. Indexers install on first use; the `scip` converter auto-downloads to `~/.cache/scip-cli/bin/`.

## For AI Agents

```bash
scip-cli skill ~/.claude/skills/scip-cli/
scip-cli skill   # dump SKILL.md to stdout
```

## Usage

```bash
scip-cli <command> [arguments]
```

| Command | Purpose |
|---------|---------|
| `refs` | Find references to a symbol |
| `code` | Definition + source snippet |
| `search` | Search symbols by pattern |
| `symbols` | List symbols in a file |
| `rdeps` | Reverse file dependencies |
| `deps` | Outbound dependencies |
| `members` | Class/interface members |
| `analyze` | SQL health dashboards |
| `reindex` | Force re-index |
| `skill` | Install or dump SKILL.md |

See `scip-cli skill` or upstream [README](https://github.com/flesler/scip-cli) for pipelines, analyze tiers, and `.scip-cli.json` options.

## Development

```bash
cargo build
cargo test                    # unit + integration (needs npx + Python scip-cli for parity tests)
cargo test --test test_cross_language_parity
cargo clippy --all-targets
cargo fmt
```

Pre-commit hook (via `cargo-husky`): `cargo fmt --check`, `cargo clippy`, `cargo test`.

**Sync upstream fixtures/docs** from Python reference:

```bash
scripts/sync-upstream.sh --apply
```

**Cross-language parity:** integration tests in `tests/test_cross_language_parity.rs` run the same commands against Python `scip-cli` and this binary on the shared `typescript-project` fixture.

## License

MIT
