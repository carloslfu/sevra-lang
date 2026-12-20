#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --profile web --lib --no-default-features --features web --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir pkg --out-name sevra target/wasm32-unknown-unknown/web/sevra.wasm
