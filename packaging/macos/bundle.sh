#!/usr/bin/env bash
# Wraps the release binary in Hed.app so macOS asks for microphone access by name.
set -euo pipefail
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
app=target/release/Hed.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/hed "$app/Contents/MacOS/hed"
sed "s/VERSION/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"
echo "$app"
