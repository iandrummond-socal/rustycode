#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bash "$ROOT/scripts/sync-overlay.sh"
bun run --cwd "$ROOT/vendor/opencode/packages/tauri-web" build
