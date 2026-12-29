#!/bin/bash
# Builds build/Voice to Text.app. macOS ties audio permissions to the app's identifier
# and signing certificate, so always run the signed bundle, not the bare binary.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --workspace
target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')
app="build/Voice to Text.app"
mkdir -p "$app/Contents/MacOS"
cp packaging/Info.plist "$app/Contents/Info.plist"
cp "$target/release/voice-to-text-app" "$target/release/voice-to-text" "$app/Contents/MacOS/"
identity=$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2; exit}')
codesign --force --sign "${identity:?no Apple Development certificate in the keychain}" "$app/Contents/MacOS/voice-to-text"
codesign --force --sign "${identity:?no Apple Development certificate in the keychain}" "$app"
codesign --verify --strict "$app"
echo "Built $app"
