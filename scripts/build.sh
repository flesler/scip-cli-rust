#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"

echo "Building release binary..."
cargo build --release

echo "Verifying crate package..."
cargo package --quiet

echo "Build complete!"
