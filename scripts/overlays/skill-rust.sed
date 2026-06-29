# Overlay for SKILL.md - adapt Python references to Rust
# Used by scripts/sync-upstream.sh

# Change Python-specific references to Rust
s/scip-cli (Python)/scip-cli (Rust)/g
s/pip install -e "\.\[dev\]"/cargo install --path ./g
s/pytest/cargo test/g
s/ruff check/cargo clippy/g
s/ruff format/cargo fmt/g
s/\([a-zA-Z0-9_]\)\.py\b/\1.rs/g
