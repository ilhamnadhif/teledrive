#!/bin/sh
set -eu
key="${HOME}/.tauri/teledrive-mac.key"
cmp "$key.pub" src-tauri/updater.pub
export TAURI_SIGNING_PRIVATE_KEY="$key"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"
npm run build
