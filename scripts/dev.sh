#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bash "$ROOT/scripts/sync-overlay.sh"
bun run --cwd "$ROOT/vendor/opencode/packages/tauri-web" dev &
VITE_PID=$!
trap 'kill $VITE_PID 2>/dev/null || true' EXIT
for _ in $(seq 1 30); do
  curl -s localhost:1420 >/dev/null 2>&1 && break
  sleep 1
done
cd "$ROOT"
"$HOME/.cargo/bin/cargo" tauri dev
