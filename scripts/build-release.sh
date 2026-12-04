#!/usr/bin/env bash
# Builds the release RustyCode.app. `tauri build` does not build the page, so this does it first (no source maps,
# no self-test page), fetches the pinned OpenCode CLI to bundle (scripts/fetch-cli.sh), then the app. The CLI is wired in
# by src-tauri/tauri.bundle.conf.json only here, so dev, test and self-test builds do not need the 220 MB binary. Output: src-tauri/target/release/bundle/macos/RustyCode.app
# Usage: build-release.sh         full app, OpenCode CLI inside (about 250 MB)
#        build-release.sh lite    small app (about 30 MB) that uses the OpenCode CLI already installed on the Mac
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bash "$ROOT/scripts/build-web.sh"
if [ "${1:-}" = "lite" ]; then
  bash "$ROOT/scripts/tauri.sh" build --bundles app
else
  bash "$ROOT/scripts/fetch-cli.sh"
  bash "$ROOT/scripts/tauri.sh" build --bundles app --config "$ROOT/src-tauri/tauri.bundle.conf.json"
fi
du -sh "$ROOT/src-tauri/target/release/bundle/macos/RustyCode.app"
