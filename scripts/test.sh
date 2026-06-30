#!/usr/bin/env bash
# Publish gate: fmt, clippy, full test suite.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"

echo "Running cargo fmt --check..."
cargo fmt --check

echo "Running cargo clippy (lib/bin strict)..."
cargo clippy --lib --bins --all-features -- -D warnings

echo "Running cargo clippy (tests relaxed)..."
cargo clippy --tests --examples -- -W clippy::all

echo "Running cargo test..."
cargo test

echo "All checks passed!"
