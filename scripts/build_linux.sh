#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> Running unit & async integration tests..."
cargo test

echo "==> Building release binary for Linux (x86_64)..."
cargo build --release

mkdir -p dist
cp target/release/jlu-smart-course dist/JLUSmartCourse
tar -czf dist/JLUSmartCourse-linux-x64.tar.gz -C dist JLUSmartCourse
rm -f dist/JLUSmartCourse
echo "==> Done: $ROOT_DIR/dist/JLUSmartCourse-linux-x64.tar.gz"
