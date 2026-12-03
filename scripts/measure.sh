#!/usr/bin/env bash
# Usage: bash scripts/measure.sh "<path to .app>" <label>
# Times launch to first on-screen window (5 runs, median) and totals memory 60 s after a launch, then
# appends a row to docs/MEASUREMENTS.md. The OpenCode service must already be running, so its cost is
# left out of both numbers. Method: scripts/window-wait.swift polls the macOS window list every 20 ms.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="$1"
LABEL="$2"
NAME="$(defaults read "$APP/Contents/Info" CFBundleName)"
EXE="$(defaults read "$APP/Contents/Info" CFBundleExecutable)"
VERSION="$(defaults read "$APP/Contents/Info" CFBundleShortVersionString)"
OUT="$ROOT/docs/MEASUREMENTS.md"
now() { python3 -c 'import time; print(time.time())'; }
app_pids() { pgrep -f "$APP/Contents/" || true; }
webkit_pids() { pgrep -f "com.apple.WebKit" || true; }
quit_app() {
  for pid in $(app_pids); do kill "$pid" 2>/dev/null || true; done
  for _ in $(seq 1 50); do [ -z "$(app_pids)" ] && return 0; sleep 0.2; done
  for pid in $(app_pids); do kill -9 "$pid" 2>/dev/null || true; done
}

opencode service status >/dev/null || { echo "the OpenCode service is not running" >&2; exit 1; }
quit_app

times=()
for run in 1 2 3 4 5; do
  t0="$(now)"
  open -n -a "$APP"
  ms="$(swift "$ROOT/scripts/window-wait.swift" "$NAME" "$t0" 90 || true)"
  echo "run $run: ${ms} ms"
  times+=("$ms")
  quit_app
  sleep 3
done
median="$(printf '%s\n' "${times[@]}" | grep -E '^[0-9]+$' | sort -n | awk '{a[NR]=$1} END {if (NR) print a[int((NR+1)/2)]; else print "n/a"}')"

# Memory: 60 s after a launch. WebKit helpers are not children of the app, so diff the pid lists.
before="$(webkit_pids | sort)"
open -n -a "$APP"
sleep 60
after="$(webkit_pids | sort)"
new_webkit="$(comm -13 <(echo "$before") <(echo "$after") | tr '\n' ' ')"
all="$(app_pids | tr '\n' ' ') $new_webkit"
rss_kb=0; count=0
for pid in $all; do
  r="$(ps -o rss= -p "$pid" 2>/dev/null | tr -d ' ' || true)"
  [ -n "$r" ] && { rss_kb=$((rss_kb + r)); count=$((count + 1)); }
done
quit_app

[ -f "$OUT" ] || printf '# Measurements\n\nLaunch time is from `open` to the first on-screen window of at least 400x300 (window list polled every 20 ms), median of 5. Memory is the total resident size of the app and its WebKit helpers 60 s after launch. The OpenCode service was already running for every row.\n\n| App | Label | Version | Date | Median launch to window (ms) | Runs (ms) | Memory (MB) | Processes |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n' > "$OUT"
printf '| %s | %s | %s | %s | %s | %s | %s | %s |\n' "$NAME" "$LABEL" "$VERSION" "$(date +%Y-%m-%d)" "$median" "${times[*]}" "$((rss_kb / 1024))" "$count" >> "$OUT"
echo "median ${median} ms, ${count} processes, $((rss_kb / 1024)) MB"
