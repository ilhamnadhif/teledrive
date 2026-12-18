#!/bin/sh
set -eu
mkdir -p dist/assets src-tauri/bin
cp design/index.html design/*.css design/*.js dist/
cp design/assets/lucide* design/assets/alps.jpg design/assets/portrait.jpg dist/assets/
cp node_modules/@prebuilt-tdlib/darwin-arm64/libtdjson.dylib src-tauri/bin/
cp node_modules/@prebuilt-tdlib/darwin-arm64/LICENSE src-tauri/bin/TDLib-LICENSE
cp node_modules/libphonenumber-js/bundle/libphonenumber-min.js dist/assets/
cp node_modules/libphonenumber-js/LICENSE dist/assets/libphonenumber-LICENSE
cp node_modules/libphonenumber-js/LICENSE.Apache dist/assets/libphonenumber-LICENSE.Apache
cp node_modules/libphonenumber-js/bundle/libphonenumber-min.js design/assets/
