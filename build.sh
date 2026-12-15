#!/usr/bin/env bash
# Build separate modules so WebGPU users never download the WebGL backend.
# Usage: ./build.sh [--serve [PORT]]
set -euo pipefail
cd "$(dirname "$0")"

build_module() {
  local output="$1"
  shift
  cargo build --release --target wasm32-unknown-unknown "$@"
  wasm-bindgen --target web --no-typescript \
    --out-dir "$output" \
    target/wasm32-unknown-unknown/release/cascade_ca.wasm
}

build_module web/pkg/webgl2 --no-default-features --features webgl
build_module web/pkg
echo "Built WebGPU and WebGL 2 in web/pkg/"

if [[ "${1:-}" == "--serve" ]]; then
  PORT="${2:-8080}"
  echo "Serving on http://localhost:${PORT}"
  python3 -m http.server "$PORT" --directory web
fi
