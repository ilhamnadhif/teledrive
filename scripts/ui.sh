#!/bin/sh
set -eu
mkdir -p dist/assets src-tauri/bin
cp index.html *.css app.js drive.js login.js desktop.js dist/
cp assets/lucide* assets/alps.jpg assets/portrait.jpg dist/assets/
cp node_modules/@prebuilt-tdlib/darwin-arm64/libtdjson.dylib src-tauri/bin/
cp node_modules/@prebuilt-tdlib/darwin-arm64/LICENSE src-tauri/bin/TDLib-LICENSE
