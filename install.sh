#!/bin/sh
# Bump the version and archive digest together.
set -eu
version=0.1.3
digest=4d9aa40fd40d7f48964fe3bbce1c8e7759644e4f5c3eb224849754002c76e389
url="https://github.com/ilhamnadhif/teledrive/releases/download/v$version/TeleDrive.app.tar.gz"
if [ "$(uname -s)" != Darwin ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ] || [ "$(sw_vers -productVersion | cut -d. -f1)" -lt 13 ]; then
  echo "TeleDrive requires Apple silicon and macOS 13 or later." >&2
  exit 1
fi
dest="$HOME/Applications"
for app in "$dest/TeleDrive.app" /Applications/TeleDrive.app; do
  if [ -e "$app" ] || [ -L "$app" ]; then
    echo "Already installed at $app. Use Check for updates or download the latest DMG."
    exit 0
  fi
done
mkdir -p "$dest"
tmp=$(mktemp -d "$dest/.teledrive-install.XXXXXXXX")
cd "$tmp"
curl -qfsSL --proto '=https' --proto-redir '=https' --retry 2 "$url" -o app.tar.gz
printf '%s  app.tar.gz\n' "$digest" | shasum -a 256 -c -
tar -xzf app.tar.gz
codesign --verify --deep --strict TeleDrive.app
mv -n TeleDrive.app "$dest/"
test ! -e TeleDrive.app
unlink app.tar.gz
cd "$dest"
rmdir "$tmp"
echo "Installed TeleDrive $version in $dest. Open TeleDrive from Finder."
