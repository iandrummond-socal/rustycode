#!/usr/bin/env bash
# Writes a clean copy of the project for a public repository: the tracked files minus the development scratch
# (compatibility screenshots, console captures, spike), saved as ONE fresh first version with no earlier history.
# The private repository's history is never published. Usage: bash scripts/export-public.sh <empty target folder>
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="${1:?usage: export-public.sh <empty target folder>}"
mkdir -p "$TARGET"
[ -z "$(ls -A "$TARGET")" ] || { echo "$TARGET is not empty" >&2; exit 1; }
# Left out on purpose: the screenshots show real session titles; the rest is scratch output, the private compatibility log or internal design notes.
EXCLUDE='^(docs/compat/|docs/first-light-console\.txt$|docs/spike-result\.json$|docs/COMPAT_REPORT\.md$|docs/superpowers/|spike/|src/\.gitkeep$)'
git -C "$ROOT" ls-files | grep -v -E "$EXCLUDE" | while IFS= read -r f; do
  mkdir -p "$TARGET/$(dirname "$f")"
  cp -p "$ROOT/$f" "$TARGET/$f"
done
git -C "$TARGET" init -q -b main
git -C "$TARGET" add -A
git -C "$TARGET" commit -q -m "RustyCode: OpenCode Desktop on Tauri"
echo "exported $(git -C "$TARGET" ls-files | wc -l | tr -d ' ') files to $TARGET as one version; author is your git identity: $(git -C "$TARGET" log -1 --format='%an <%ae>')"
