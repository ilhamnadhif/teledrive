#!/bin/sh
set -eu
for f in app.js drive.js desktop.js login.js tests/fixture.js; do node --check "$f"; done
npm run prepare-ui
cd src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -- --test-threads=1
