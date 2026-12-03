#!/usr/bin/env bash
# Builds the debug app on its built assets (tauri://localhost), runs it in self-test mode, prints the result.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The self-test page and source maps are built only for this run; release builds leave them out.
RUSTYCODE_SELFTEST=1 bash "$ROOT/scripts/build-web.sh"
find "$ROOT/dist/renderer/assets" -name '*.wasm' -exec basename {} \; | sort | head -n 1 > "$ROOT/dist/renderer/selftest-wasm.txt"
mkdir -p /private/tmp/opencode-selftest
bash "$ROOT/scripts/tauri.sh" build --debug --no-bundle
rm -f "$ROOT/selftest-result.json"
OPENCODE_TAURI_SELFTEST=1 "$ROOT/src-tauri/target/debug/rustycode" >"$ROOT/selftest-app.log" 2>&1 &
APP=$!
for _ in $(seq 1 120); do
  [ -s "$ROOT/selftest-result.json" ] && break
  kill -0 "$APP" 2>/dev/null || break
  sleep 1
done
kill "$APP" 2>/dev/null || true
if [ ! -s "$ROOT/selftest-result.json" ]; then
  echo "selftest: no result file; app log tail:" >&2
  tail -20 "$ROOT/selftest-app.log" >&2
  exit 1
fi
cat "$ROOT/selftest-result.json"
python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["ok"] else 1)' "$ROOT/selftest-result.json"
