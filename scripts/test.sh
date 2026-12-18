#!/bin/sh
set -eu
for f in design/*.js design/tests/*.js; do node --check "$f"; done
node --test design/tests/*.test.js
npm run prepare-ui
cd src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
