#!/usr/bin/env bash
# Copies overlay/packages/tauri-web into the vendor workspace. The vendor copy is disposable;
# every edit goes to overlay/, never to vendor/opencode/packages/tauri-web/.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$ROOT/vendor/opencode/packages/tauri-web"
rsync -a --delete --exclude node_modules "$ROOT/overlay/packages/tauri-web/" "$ROOT/vendor/opencode/packages/tauri-web/"
