#!/bin/sh
# Builds the engine that index.html loads.
set -e
cd "$(dirname "$0")/.."
RUSTFLAGS="-C link-arg=-zstack-size=16777216" CARGO_PROFILE_RELEASE_OPT_LEVEL=s cargo build --release --target wasm32-unknown-unknown --no-default-features --lib
{ printf 'const WASM="'; base64 -w0 target/wasm32-unknown-unknown/release/wasurena.wasm; printf '";\n'; } > web/engine.js
