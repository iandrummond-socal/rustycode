#!/usr/bin/env bash
# Read-only: is there a RustyCode instance worth driving, and what is it? Starts, stops and clicks nothing.
# Usage: bash doctor.sh        Exit 0 = instance up with a visible window. Exit 1 = something below says FAIL.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../../../.." && pwd)"
fail=0
say() { printf '%-10s %s\n' "$1" "$2"; }

pids=$(pgrep -f 'RustyCode\.app/Contents/MacOS/rustycode$' || true)
if [ -z "$pids" ]; then
  say "app" "FAIL not running (the shell is Contents/MacOS/rustycode)"; fail=1
else
  n=$(echo "$pids" | wc -l | tr -d ' ')
  say "app" "up, pid $(echo $pids | tr '\n' ' ')"
  [ "$n" -gt 1 ] && { say "app" "FAIL $n shells; the app allows one instance, so something is wrong"; fail=1; }
  bin=$(ps -o command= -p "$(echo "$pids" | head -1)")
  app="${bin%/Contents/MacOS/*}"
  say "path" "$app"
  say "version" "$(defaults read "$app/Contents/Info" CFBundleShortVersionString 2>&1) (source says $(grep -m1 '"version"' "$ROOT/src-tauri/tauri.conf.json" | tr -d ' ",' | cut -d: -f2))"
  say "bundle" "$(defaults read "$app/Contents/Info" CFBundleIdentifier 2>&1)"
fi

svc=$(pgrep -fl 'opencode-cli serve --service' || true)
if [ -z "$svc" ]; then say "service" "none running (the app starts it on launch)"
else say "service" "shared OpenCode service up: $(echo "$svc" | head -1 | cut -c1-90)"; fi

if win=$(swift "$HERE/window-info.swift" RustyCode 2>/dev/null); then say "window" "$win  (id size position)"
else say "window" "FAIL no visible window (hidden with the red button, another Space, or still starting; cold start can take ~20 s)"; fail=1; fi

if swift "$HERE/ax-dump.swift" RustyCode 1 >/dev/null 2>/tmp/rustycode-ax.err; then say "a11y" "terminal is trusted for Accessibility"
else say "a11y" "no AX read: $(head -1 /tmp/rustycode-ax.err)"; fi
rm -f /tmp/rustycode-ax.err

say "screen" "$(system_profiler SPDisplaysDataType 2>/dev/null | grep -m1 Resolution | sed 's/^ *//')"
exit $fail
