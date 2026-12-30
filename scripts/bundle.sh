#!/bin/bash
# Builds build/Voice to Text.app. macOS ties audio permissions to the app's identifier
# and signing certificate, so always run the signed bundle, not the bare binary.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --workspace
target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])')
app="build/Voice to Text.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks"

# The library that runs the speaker model: Microsoft's official build, checked and kept for the next time.
version=1.32.0
checksum=8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043
archive="build/onnxruntime-osx-arm64-$version.tgz"
if ! shasum -a 256 -c - <<<"$checksum  $archive" >/dev/null 2>&1; then
  curl --fail --silent --show-error --location --output "$archive" \
    "https://github.com/microsoft/onnxruntime/releases/download/v$version/$(basename "$archive")"
  shasum -a 256 -c - <<<"$checksum  $archive"
fi
tar -xzOf "$archive" "onnxruntime-osx-arm64-$version/lib/libonnxruntime.$version.dylib" \
  > "$app/Contents/Frameworks/libonnxruntime.dylib"

cp packaging/Info.plist "$app/Contents/Info.plist"
cp "$target/release/voice-to-text-app" "$target/release/voice-to-text" "$app/Contents/MacOS/"
identity=$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2; exit}')
for part in Frameworks/libonnxruntime.dylib MacOS/voice-to-text; do
  codesign --force --sign "${identity:?no Apple Development certificate in the keychain}" "$app/Contents/$part"
done
codesign --force --sign "${identity:?no Apple Development certificate in the keychain}" "$app"
codesign --verify --strict "$app"
echo "Built $app"
