#!/usr/bin/env bash
# Wraps the release binary in Hed.app so macOS asks for microphone access by name.
set -euo pipefail
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
app=target/release/Hed.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/hed "$app/Contents/MacOS/hed"
# The built-in AI. packaging/llama-server.sh builds it.
cp target/release/llama-server "$app/Contents/MacOS/llama-server"
cp target/release/llama.cpp-LICENSE.txt "$app/Contents/Resources/"
codesign --force --sign - "$app/Contents/MacOS/llama-server"
cp assets/icon/hed.icns "$app/Contents/Resources/hed.icns"
sed "s/VERSION/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"
echo "$app"
