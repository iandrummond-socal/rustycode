#!/usr/bin/env bash
# Packages the built RustyCode.app as a zip with a checksum, ready to attach to a release.
# Run scripts/build-release.sh (or build-release.sh lite) first. Output: dist-release/RustyCode-<version>[-lite]-macos-arm64.zip (+ .sha256)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="$ROOT/src-tauri/target/release/bundle/macos/RustyCode.app"
[ -d "$APP" ] || { echo "no RustyCode.app: run scripts/build-release.sh first" >&2; exit 1; }
VERSION="$(defaults read "$APP/Contents/Info" CFBundleShortVersionString)"
OUT="$ROOT/dist-release"
# A build without the CLI inside is named -lite, so the two kinds can never be mistaken for each other.
KIND=""; [ -e "$APP/Contents/MacOS/opencode-cli" ] || KIND="-lite"
ZIP="$OUT/RustyCode-$VERSION$KIND-macos-arm64.zip"
mkdir -p "$OUT"
rm -f "$ZIP" "$ZIP.sha256"
# ditto keeps the app's signature, permissions and extended attributes intact; a plain zip does not.
ditto -c -k --keepParent "$APP" "$ZIP"
( cd "$OUT" && shasum -a 256 "$(basename "$ZIP")" > "$(basename "$ZIP").sha256" )
du -h "$ZIP" | cut -f1 | xargs echo "package:"
cat "$ZIP.sha256"
