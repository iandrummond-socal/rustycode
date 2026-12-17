# Moving RustyCode to a newer OpenCode release

RustyCode is OpenCode's own web app (a pinned copy under `vendor/opencode`) in a Rust shell.
One file pins which OpenCode release it is built from: `upstream.lock`.
This page is the whole upgrade, in order.
Steps 3 to 6 were dry-run against the current pin (v2.4.4) on 4 Dec 2026, changing nothing, and passed.
Step 1's lookup command was run too.
Steps 7 to 10 are the same scripts the 0.1.x releases used, but were not re-run as a set.

## What is pinned, and where

| Pin | File | What reads it |
| --- | --- | --- |
| OpenCode tag, commit and repo | `upstream.lock` (`UPSTREAM_TAG`, `UPSTREAM_SHA`, `UPSTREAM_URL`) | `scripts/fetch-upstream.sh` |
| The CLI the app bundles and expects | `upstream.lock` (`EXPECTED_CLI_VERSION`) | `scripts/fetch-cli.sh`, and `src-tauri/build.rs` (so the Rust code and the version check use the same number) |
| Our changes to OpenCode's own files | `patches/*.patch` (one today: `0001-sidecar-password.patch`) | `scripts/fetch-upstream.sh` |
| Our changes to the web app | `overlay/packages/tauri-web/` (a copy of it is synced into `vendor/`) | `scripts/sync-overlay.sh`, and the build-time patches in `overlay/packages/tauri-web/vite.config.ts` |
| Which OpenCode desktop calls the shell must answer | `inventory/tiers.json` | `inventory/inventory.ts` and the Rust test in `src-tauri/src/rpc.rs` |

Never edit anything under `vendor/`.
It is disposable and rebuilt from the pin.

## The steps

1. **Pick the release.**
   Find the new tag on the OpenCode repo and note its commit.
   The CLI version is the tag without the `v` (tag `v2.4.5` means CLI `2.4.5`).
   Check that the CLI package exists: `bun pm view @opencode/cli-darwin-arm64@2.4.5 version`.
2. **Edit `upstream.lock`.**
   Set `UPSTREAM_TAG`, `UPSTREAM_SHA` and `EXPECTED_CLI_VERSION` together.
   Nothing else holds a version number that has to be changed by hand.
3. **Rebuild the vendor copy.**
   `bash scripts/fetch-upstream.sh`.
   It resets `vendor/opencode` to the pinned commit, applies `patches/`, syncs the overlay and installs.
   It only touches `vendor/`.
   - If a patch fails, it stops and names it.
     Apply it by hand with `git -C vendor/opencode apply --3way patches/<name>.patch`, resolve the conflict inside `vendor/opencode`, then regenerate the patch file from the result (`git -C vendor/opencode diff > patches/<name>.patch`, keeping its name and order) and run this step again from the top.
4. **Check the desktop calls.**
   `bun inventory/inventory.ts --check`.
   It must print `inventory ok: N tags match upstream`.
   - If it lists new or changed tags, add each to `inventory/tiers.json` (a tier and a note), then either implement it in `src-tauri/src/handlers/` or add it to the stub list in `src-tauri/src/rpc.rs`.
     A tag must be handled or stubbed exactly once; the Rust test below enforces it.
   - Then `bun inventory/inventory.ts --write` rewrites `docs/BRIDGE_INVENTORY.md` from `tiers.json`.
5. **Run the tests.**
   `bun test inventory` and `cargo test --manifest-path src-tauri/Cargo.toml` (137 pass, 1 ignored today).
   Then `bun run --cwd vendor/opencode/packages/tauri-web typecheck`.
   It checks our overlay code against the new OpenCode code, so it fails when a function or type we import from OpenCode changed shape (the desktop pet's feed relies on several; see below).
   The page build in step 6 does not catch that.
6. **Build the web app.**
   `bash scripts/build-web.sh`.
   Our build-time patches in `vite.config.ts` look for exact pieces of OpenCode's code and throw if a piece is missing or appears twice.
   A throw here means upstream changed that code: read the plugin's comment, find the new shape in `vendor/opencode`, update the anchor in `vite.config.ts`, and build again.
   Fix the anchor; never loosen the check.
   The typecheck in step 5 does not see these patches, so a clean typecheck says nothing about them.
7. **Fetch the new bundled CLI.**
   `bash scripts/fetch-cli.sh`.
   It downloads the pinned CLI, signs it ad hoc, and refuses to continue if `--version` does not match the pin.
8. **Run the self-test.**
   Quit RustyCode first (the app allows one copy at a time, so a running one swallows the test).
   `bash scripts/selftest.sh` must exit 0.
9. **Check it by hand.**
   Build and open a lite build (`bash scripts/build-release.sh lite`), then walk the list in `docs/COMPAT_REPORT.md` quickly: launch, a session end to end, the terminal, the Context pane (the usage block too), the sidebar, a window drag, an external link.
10. **Ship it** the usual way: bump the version in `src-tauri/tauri.conf.json` and line 3 of `src-tauri/Cargo.toml`, add a `docs/DECISIONS.md` entry, then `bash scripts/build-release.sh lite`, `bash scripts/package.sh`, the same two for the full build, and publish.

## What the desktop pet relies on

The desktop pet's feed (`overlay/packages/tauri-web/src/pet/index.ts`) runs inside OpenCode's page and uses OpenCode's own code rather than copies of it.
After an upgrade, check these still exist and mean the same thing:

- **The anchor.** The `petFeed` plugin in `vite.config.ts` puts `<PetFeed />` in `MainShell` (`packages/app/src/shell/shell.tsx`), on the line before `<Titlebar verticalTabs={verticalTabs() ? { mount: state.tabsMount } : undefined} />`.
  If that line moved or changed, step 6 throws; put the feed back somewhere that stays mounted across routes and sits inside every provider `createSessionInbox` needs.
- **`createSessionInbox`** (`packages/app/src/shell/titlebar/inbox-model.ts`) and its `entries`, `loading`, `selected` and `byKey`, plus `inboxArchived` and the six `InboxStatus` values.
  The feed maps those six to its four states in `src/pet/rules.ts` (`UpstreamStatus`, `petState`); a new status fails the typecheck and needs a rule there and a test.
- **`openNotificationSession`** (`packages/app/src/shell/notifications/notification.tsx`), which a pet click uses to open a session in any sidebar layout.
- **The `session.execution.*` events** (`started`, `succeeded`, `failed`, `interrupted`, the last with its `reason`), read through each server's `data.on`, plus `session.archived`, `session.deleted` and `server.connected`.
  The hop and the droop come only from these events; if they stop firing, the pet never hops or droops, and no test fails.
- **The server and session plumbing:** `useServers().visible`, `useGlobal().serverCtx`, `useTabs`, `sdk.connection.status()`, `sdk.api.session.active()`, and `data.session.get`, `sync` and `missing`.

Step 5's typecheck catches a changed name or signature in any of these.
It cannot catch a change in meaning, such as an event that still exists but fires at a different moment.
For that, after an upgrade, run the pet's live check in `.claude/skills/verify-rustycode/features/desktop-pet.md` in the pet test app.

## If it goes wrong

- Everything lives in git, so `git checkout upstream.lock patches overlay` returns to the working pin, then run steps 3 and 7 to rebuild the vendor copy and the bundled CLI.
- A version mismatch between the running OpenCode service and the bundled CLI shows the app's own dialog (checkpoint 8); it never kills a service that belongs to OpenCode.app.
- Releases move fast: if the new tag changes the desktop's calls a lot (step 4), stay on the current pin and note why in `docs/DECISIONS.md`.

## Not covered here

- Signing and notarization: deferred until there is an Apple Developer account (see `docs/DECISIONS.md`).
- An in-app updater: skipped on purpose; updating means this page plus a new release.
