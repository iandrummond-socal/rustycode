#!/usr/bin/env bash
# Saves a screenshot of the RustyCode window (just the window, no other apps, no shadow) as evidence.
# Usage: bash shot.sh <label>      Prints the saved path. Needs the window on screen (run doctor.sh first).
# Evidence goes to <repo>/.verify/evidence/, which is git-ignored on purpose: the shots show real session titles
# and scripts/export-public.sh would publish anything tracked. Nothing in this skill ever deletes that folder.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../../../.." && pwd)"
label="${1:?usage: shot.sh <label>}"
out="$ROOT/.verify/evidence"
mkdir -p "$out"
win=$(swift "$HERE/window-info.swift" RustyCode) || { echo "shot: no visible RustyCode window" >&2; exit 1; }
file="$out/$(date -u +%Y%m%dT%H%M%SZ)-${label}.png"
screencapture -x -o -l "${win%% *}" "$file"
[ -s "$file" ] || { echo "shot: empty capture (a leftover process with an undrawn window causes this; see DECISIONS D13)" >&2; exit 1; }
echo "$file"
