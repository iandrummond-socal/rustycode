#!/usr/bin/env bash
# Clone or reset vendor/opencode to the pinned commit, apply patches/, sync the overlay, install.
# Every git call is pinned to vendor/opencode with -C; nothing here touches any other repo.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=/dev/null
source "$ROOT/upstream.lock"
VENDOR="$ROOT/vendor/opencode"

if [ ! -d "$VENDOR/.git" ]; then
  mkdir -p "$ROOT/vendor"
  git clone --filter=blob:none "$UPSTREAM_URL" "$VENDOR"
fi

git -C "$VENDOR" fetch --tags origin
git -C "$VENDOR" checkout --force "$UPSTREAM_SHA"
git -C "$VENDOR" reset --hard
# Remove untracked files inside vendor/opencode only (e.g. the synced overlay), keeping installs.
git -C "$VENDOR" clean -fd -e node_modules

HEAD_SHA="$(git -C "$VENDOR" rev-parse HEAD)"
if [ "$HEAD_SHA" != "$UPSTREAM_SHA" ]; then
  echo "vendor/opencode is at $HEAD_SHA, expected $UPSTREAM_SHA" >&2
  exit 1
fi

shopt -s nullglob
for p in "$ROOT"/patches/*.patch; do
  if ! git -C "$VENDOR" apply --3way "$p"; then
    echo "patch failed: $(basename "$p")" >&2
    exit 1
  fi
done
shopt -u nullglob

if [ -f "$ROOT/scripts/sync-overlay.sh" ]; then
  bash "$ROOT/scripts/sync-overlay.sh"
fi

bun install --cwd "$VENDOR"
