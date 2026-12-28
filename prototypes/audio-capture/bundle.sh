#!/bin/bash
# Builds and signs the prototype app. macOS ties audio permissions to the signature.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')
app=build/CapturePrototype.app
mkdir -p "$app/Contents/MacOS"
cp Info.plist "$app/Contents/Info.plist"
cp "$target/release/audio-capture-prototype" "$app/Contents/MacOS/"
identity=$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2; exit}')
codesign --force --sign "${identity:?no Apple Development certificate}" "$app"
codesign --verify --strict "$app"
echo "$app"
