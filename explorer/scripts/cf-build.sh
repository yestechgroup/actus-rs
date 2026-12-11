#!/usr/bin/env bash
# Build command for Cloudflare Workers Builds (root directory: explorer).
# The build image has Node but no Rust toolchain, so install what the wasm
# build needs, then build the engine and the app. Dependencies are already
# installed by Workers Builds (npm ci) before this runs.
set -euo pipefail

if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
# shellcheck disable=SC1091
. "$HOME/.cargo/env"
rustup target add wasm32-unknown-unknown

if ! command -v wasm-pack >/dev/null 2>&1; then
  cargo install wasm-pack --version 0.15.1 --locked
fi

npm run wasm
npm run build
