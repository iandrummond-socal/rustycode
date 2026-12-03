#!/usr/bin/env bash
# Downloads the OpenCode CLI pinned in upstream.lock and places it where the release build bundles it:
#   src-tauri/binaries/opencode-cli-aarch64-apple-darwin   (Tauri's sidecar naming: name + target triple)
#   src-tauri/binaries/opencode-cli.version                (lets the app read the version without starting the binary)
# Same source as upstream's own desktop build (packages/desktop/script/utils.ts): the @opencode/cli-darwin-arm64 package.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^EXPECTED_CLI_VERSION=//p' "$ROOT/upstream.lock")"
[ -n "$VERSION" ] || { echo "EXPECTED_CLI_VERSION missing from upstream.lock" >&2; exit 1; }
DEST="$ROOT/src-tauri/binaries"
OUT="$DEST/opencode-cli-aarch64-apple-darwin"
if [ -x "$OUT" ] && [ "$(cat "$DEST/opencode-cli.version" 2>/dev/null)" = "$VERSION" ]; then
  echo "bundled CLI $VERSION already in place"
  exit 0
fi
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
bun install --no-save --cwd "$TMP" "@opencode/cli-darwin-arm64@$VERSION" --os=darwin --cpu=arm64 >/dev/null
PKG="$TMP/node_modules/@opencode/cli-darwin-arm64"
mkdir -p "$DEST"
install -m 755 "$PKG/bin/opencode" "$OUT"
# Ad-hoc signature, as upstream does; Apple Silicon will not run an unsigned binary.
codesign --force --sign - "$OUT"
GOT="$("$OUT" --version | tail -n 1 | sed 's/.* v//')"
if [ "$GOT" != "$VERSION" ]; then
  echo "fetched CLI reports $GOT, expected $VERSION" >&2
  rm -f "$OUT"
  exit 1
fi
printf '%s' "$VERSION" > "$DEST/opencode-cli.version"
echo "bundled CLI $VERSION ready: $(du -h "$OUT" | cut -f1)"
