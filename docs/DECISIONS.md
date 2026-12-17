# Decisions

One line per decision, with its why.

- D1: Pinned to OpenCode v2.4.3 because it matches the installed CLI and OpenCode.app.
- D2: The transport is swapped at `ipc-client.ts` instead of rewriting the renderer, so upstream renderer code runs unchanged.
- D3: The app uses the shared background service (`serve --service`, `service.json`) instead of the old Tauri per-app sidecar, so this app and OpenCode.app share sessions without fighting over the port.
- D4: macOS verification uses a self-test harness plus screenshots, because Tauri WebDriver does not support macOS.
- D0a (process, 2 Dec 2026): Checkpoint 0 was built by the orchestrator directly rather than by spawned builders, to save the user's limited usage allowance; it is installs plus four small files.
- D0b (toolchain, 2 Dec 2026): Homebrew's rustup can no longer self-install (`rustup-init` is absent and the binary refuses its flags), so the stable toolchain is installed with Homebrew's `rustup toolchain install`, and `~/.cargo/bin/{cargo,rustc,rustup,...}` are symlinks to Homebrew's proxies so every `$HOME/.cargo/bin/cargo` path in the plan still works.
- D5: `app.security.csp` is null because upstream OpenCode has no CSP.
- D6: icons are upstream MIT assets, kept for a personal build; a public release should use its own icon.

D7: Path A (the plan's D5), pass the service password to the window.
The checkpoint 3 spike ran inside a real WKWebView at origin `tauri://localhost`, and all three tests passed.
A: `GET /api/info` with a Basic `Authorization` header got 200 and version 2.4.3, so CORS accepts the header from that origin.
B: the `/api/event` stream stayed open for 180 s with 16 chunks and no drop, so the old idle-drop bug (W6) did not show up in this test.
C: session, terminal, connect-token and WebSocket worked, and `echo spike` came back; the test terminal and session were deleted afterwards.
Evidence: `docs/spike-result.json`. No window screenshot was taken for this checkpoint.

D8: the password reaches (the plan's D6) the page.
Electron never gives the renderer the password, but WKWebView has no request-header hook, so patch 0001 passes it through.
It only opens the local service on 127.0.0.1, which any process of this user can already read from `service.json`.

D9: three small differences from the plan, found while building checkpoint 4.
The clipboard image `buffer` is decoded to an `ArrayBuffer`, because upstream's `ClipboardImage` type says so (the plan said `Uint8Array`).
Workspace packages are linked inside `packages/tauri-web/node_modules`, not at the vendor root, so the install check looks there.
`bun --cwd <dir> run <script>` only prints help and still exits 0, so scripts here use `bun run --cwd <dir> <script>`, or `bun --cwd <dir> typecheck` for the upstream typecheck shorthand.
The tsconfig maps `@/*` to the app's `src/*`, because the shared types reach into the app.
- D10: `tauri.conf.json` `frontendDist` moved from the CP2 `../spike` placeholder to `../dist/renderer`; until then the app loaded the spike page, which the first-light run caught.
- D11: the init script forwards page errors, resource load failures and `console.warn/error` to the Rust log through `AppRecordFatalRendererError`, so a blank or broken window is diagnosable without Web Inspector.
- D12: M1 plugin RPCs, deep links, toasts and the Windows taskbar tags are answered by the `STUBBED` table in `rpc.rs`; `handlers/plugins.rs` holds only the tests that pin those shapes.
D13: the compatibility run drives the app as a real bundle, `RustyCode.app` (`bash scripts/tauri.sh build --debug --bundles app`, then `open` it), because the bare debug binary has no app identity and the computer-use tools can only target an app by bundle id.
Window screenshots also work from the shell with `screencapture -x -o -l <window id>`; the earlier "could not create image" failure came from a leftover process whose window was not drawn, not from a missing permission.
Cold start of a fresh launch shows the OpenCode logo for roughly 20 seconds before the home screen; record this under C1 and compare with OpenCode.app in CP10.

## D14 — Native menu labels are English for now (2 Dec 2026)

`menu.rs` builds the menu bar from upstream's tree with English labels.
Upstream sends a translated bundle through `AppSetNativeTranslations`; this shell does not apply it yet.
Menu clicks cannot be told from shortcuts, so every `cmd:` item sends `accelerator: true`.
New Window is shown but disabled (one window in this version); Install CLI is left out until Milestone 3.
Checked live: all seven menus, Settings (Cmd+,), New Session (Cmd+N), Zoom In and Actual Size (Cmd+= and Cmd+0).

## D15 — Pinned to upstream v2.4.4, and any 2.4.x service is accepted (2 Dec 2026)

OpenCode.app auto-updated to 2.4.4 and restarted the shared service, locking out a build pinned to 2.4.3.
Re-pinned to v2.4.4 (`5b84793`): deep links became `AppTakeDeepLinks` plus a `DeepLinkReceived` event, and a pop-out settings window added `WindowOpenSettings` and `WindowNavigate`.
The first answers an empty list; the settings call answers false, so settings stay in the one window.
`service::compatible` now accepts the same major.minor (2.4.3 and 2.4.4 both work); a different minor or major still shows the recovery dialog.
Re-pin on purpose for each new minor release: run `scripts/fetch-upstream.sh`, `bun inventory/inventory.ts --check`, the Rust tests and `scripts/selftest.sh`.
Notifications: `preload.js` always replaces `Notification` (WKWebView's own never shows a banner here); the banner request is accepted by the shell, but a visible banner is not yet confirmed from the `.app` (macOS may ask for permission).

## D16 — Window details, file drops and quit behaviour (2 Dec 2026)

**Traffic lights.** Tauri 2.13 has no call to move them after the window exists. The position upstream sends is saved (`trafficLightX`, `trafficLightY`) and used when the window is created on the next launch.
**Pinch zoom.** `WindowSetPinchZoomEnabled` sets WKWebView's `allowsMagnification` (default off) and sends `WindowPinchZoomChanged`. The saved choice is applied at launch.
**Background colour.** `AppSetBackgroundColor` also sets the window colour, so a resize shows no white flash.
**File drops (W8).** `getPathForFile` returns an empty path here. Upstream (`attachments.ts`) then does the following: images and other media still travel inline; any other file is staged by uploading its bytes to the service instead of being referenced by its path. So drops work, and the only cost is a copy of a large non-media file. Not changed: a native drag-drop handler would need path matching by name and size, and is worth doing only if large drops feel slow. The real Finder drop (C12) is still for the user to try.
**Closing the last window.** Like upstream on macOS, the app stays in the Dock: the red button hides the window (so bringing it back is instant, with no 20 s cold start) and a Dock click shows it again. Cmd+Q quits.
**Quitting.** The service keeps running by default, because OpenCode.app shares it. If the user turns "keep running" off, quitting stops the service for both apps; upstream's own settings screen carries the wording for that.

D17: the app is RustyCode (2 Dec 2026). Bundle `RustyCode.app`, identifier `dev.iandrummond.rustycode`, Cargo package `rustycode` (the library keeps its name `opencode_tauri_lib`). Everything the user reads says RustyCode; OpenCode is credited in About ("Built on OpenCode (MIT license)") and its own products (Go, Zen, Free, Console) and account screens keep their names. Nothing under `vendor/` is edited: the logo and the new-session wordmark are swapped for our own components, and interface text is rewritten while building (`overlay/packages/tauri-web/vite.config.ts`: `redirectBrand`, `rebrand`). The icon is drawn by `scripts/make-icon.swift` (source `branding/icon-1024.png`). On first launch `migrate.rs` copies settings, drafts and window position from the old `dev.iandrummond.opencode-tauri` folder, never overwriting or deleting; macOS asks again for notification permission because the identity changed. Known gap: inflected forms in some languages ("OpenCodes") are not rewritten.

D18: startup waits for nothing from plugins this shell lacks. `PluginList` reports the SSH plugin as off with an error, so the page's startup gate (which waits for every plugin server source) settles at once instead of sitting out its 20 s timer.

D19: a release app ships no source maps and no self-test page (`RUSTYCODE_SELFTEST=1` builds them, `scripts/selftest.sh` only). Release builds go through `scripts/build-release.sh` because `tauri build` does not build the page. App size 60 MB to 46 MB. `selftest.sh` now runs the `rustycode` binary (it had kept launching the pre-rename `opencode-tauri`, so passes between the rename and this fix ran a stale build; the live checks in the real window were unaffected). Office-file viewers removed on the user's call (60 to 46 to 30 MB in total). Kept on purpose: the code-highlighting grammars, because they are a feature; `window.electron` in the preload, because upstream's page reads it.

D20: release builds bundle the pinned OpenCode CLI as a Tauri sidecar (`scripts/fetch-cli.sh`, `src-tauri/tauri.bundle.conf.json`, used only by `scripts/build-release.sh`). It wins over every CLI on PATH, so the app no longer needs Homebrew's copy; a CLI the user chose in the recovery dialog (`cliPath`) still wins over it. The bundled CLI's version is taken as the pin without starting it (the fetch script verifies it), which saves a spawn of the 231 MB binary. It still shares the service (`service.json`) with OpenCode.app: whichever app starts first runs it.

## D21: select several sidebar sessions and archive them together (3 Dec 2026, requested by the user)

- **Where:** the sidebar's session cards are `InboxSessionCard` in `titlebar/inbox.tsx` (not the Recent list in `recent-sessions.tsx`, which looks like the obvious place and is not what the sidebar renders; found by logging what a click lands on).
- **How:** a build-time patch (`multiselect` in `overlay/packages/tauri-web/vite.config.ts`) adds three small edits to that file; the behaviour lives in `src/multiselect/` (rules in `selection.ts` with tests, DOM and bar in `index.ts`). Each patch anchor must match exactly once or the build fails, so an upstream change cannot silently drop the feature. The plugin runs before the app plugin, which compiles the source to JS and would leave nothing to match.
- **Input:** Cmd click toggles, Shift click selects a range, a plain click clears and opens as before. Handlers sit on the document in the capture phase, because Solid has no capture-phase JSX attribute (`onClickCapture` and `onCapture:` both compile to a listener that never fires). Ctrl click is the Mac's right click and is left alone.
- **Archive:** each card registers its own Archive action and the bar calls those, so a failure shows OpenCode's usual error for that one session and the others still archive. Delete is deliberately not offered in bulk.
- **Proven live** with real Cmd and Shift clicks: select, highlight, deselect, Escape, range, the bar's Archive, and the right-click Archive on a selected card; the test sessions were unarchived afterwards.


## D22: the Context tab's "Raw messages" list starts folded (3 Dec 2026, requested by the user)

- **Why:** the list of raw message rows ran for the whole height of the right-hand pane and is rarely needed.
- **How:** a second build-time patch (`contextCollapse` in `overlay/packages/tauri-web/vite.config.ts`) edits `packages/gui-plugins/src/context/tab.tsx`: the heading becomes a button with an arrow and the message count, and the list only renders while open. Same fail-loudly rule as D21 (each anchor must match exactly once). The choice is kept in `localStorage` (`rustycode.rawMessages`), folded by default. Export session is unchanged.
- **Proven live** in a lite build: folded on open, click opens, click folds.

## D23: the sidebar's Working section sits above Recent (3 Dec 2026, requested by the user)

- **Why:** Working was a shelf pinned to the bottom corner of the sidebar, far from the New session button where the eye is.
- **How:** a third build-time patch (`sidebarWorking` in `overlay/packages/tauri-web/vite.config.ts`) on `titlebar/inbox.tsx`. OpenCode has a shelf/inline setting, but inline puts Working below Recent, so the placement is forced off the shelf and the section is moved ahead of Recent, in the list and in the keyboard order (Cmd 1-9, Option up/down). The built-in placement menu choice no longer changes anything. Same fail-loudly rule as D21 and D22.
- **Proven live** in a lite build: Working under New session and above Recent, the shelf gone.

## D24: sub-agents show under their session in Working (3 Dec 2026, requested by the user)

- **Why:** OpenCode's sidebar lists only top-level sessions (the list is fetched with `parentID: null`), so the sub-agents a session launches were invisible there. The parent already counted as Working while only its sub-agents ran; what was missing was a view of them.
- **How:** the `sidebarWorking` patch in `overlay/packages/tauri-web/vite.config.ts` wraps each sidebar session card in a fragment and follows it with `renderSubAgents` (`src/subagents/index.ts`). While the parent is Working, each child session in its family that is itself busy gets a small indented row with a pulsing dot and its title; clicking opens that child. Nothing is stored; the rows follow the live session data. Not part of the Cmd 1-9 / Option arrow order and no archive or delete menu on them.
- **Verification:** built into the page and the sidebar renders normally with nothing running. The rows themselves were tested by the user on a lite build, not by me (no sub-agent was running when I looked).

## D25: status dots on the sidebar's session cards (3 Dec 2026, requested by the user; recoloured in 0.1.6)

- **What:** a dot at the top right of each session card. Running: a blue blinking dot (the sub-agent rows use the same blue). Blocked on a permission request or a question (`approval`, `input`): an orange-red dot with a ring that keeps pulsing outward, plus a faint orange-red tint on the row. Done (finished, not yet opened): a solid green dot. Failed: a solid crimson dot (not asked for; a failed session is treated as blocked).
- **How:** plain CSS in `overlay/packages/tauri-web/src/status/index.ts`, keyed on the `data-status` attribute OpenCode already puts on every card, imported by the `sidebarWorking` patch. No card code changed, so there is no anchor to break. OpenCode's own small ring and timer at the bottom right of a running card is kept.
- **Reduce Motion:** the user's Mac has macOS Reduce Motion on. 0.1.5 switched the dots' animation off under it, so the running dot sat solid; 0.1.6 keeps the opacity blink under Reduce Motion (only the spreading ring becomes the same slow blink).
- **Colour history:** 0.1.5 shipped orange running and amber-then-yellow blocked; 0.1.6 is the user's choice of blue, orange-red and green.
- **Verification:** in a lite build the dot was seen blinking on a real running session (orange, before the recolour). The blue, orange-red, green and crimson states were not seen by me; no session was running, blocked, done or failed when I looked. The colours are in the shipped page.

## D26: the right panel's header buttons work on every session (4 Dec 2026, reported by the user)

- **Problem:** the context ring, "Session details" and "Toggle review" buttons did nothing on recently opened sessions. They worked on older sessions.
- **Cause (read in OpenCode's source, confirmed by the fix working):** the right panel's open/closed state is stored per open tab (`setRegion` in `shell/tabs/tabs.tsx` returns when there is no tab). The Inbox sidebar opens a session without making a tab, so on those sessions the buttons wrote nothing. Older sessions that still had a saved tab were fine. Not caused by the sidebar patches (a build without them failed the same way).
- **Fix:** the `sharedSidePanel` patch in `overlay/packages/tauri-web/vite.config.ts` makes the setting "Keep side panel open across sessions" default to on. That setting bypasses the per-tab store. A value the member sets in Settings still wins. Side effect: opening or closing the panel in one session applies to all.
- **Verification:** the user opened the previously dead sessions in the 0.1.7 lite build and the buttons worked. Not re-tested on the full build by me.

## D27: subscription usage bars in the Context pane (4 Dec 2026, requested by the user)

- **What:** a "Subscription usage" block at the top of the Context pane, folded with an arrow (the choice is remembered). One card per provider, bars with the percent used and the reset time. OpenAI shows Session and Week; OpenCode Go shows Session, Week and Month. A bar turns orange-red at 90% and over. A source that can't be read shows "Unavailable" and the reason, never a stale bar. The user chose this layout (option B) from three mock-ups.
- **How (Rust, `src-tauri/src/usage.rs`):** two read-only Tauri commands, `usage_openai` and `usage_go`, registered beside the RPC commands (not new RPC tags, which the tag inventory test guards). OpenAI: starts the installed `codex app-server` and asks `account/rateLimits/read` with the login Codex already holds. OpenCode Go: reads the OpenCode OAuth access token from OpenCode's own database with `/usr/bin/sqlite3 -readonly`, then `GET https://opencode.ai/inference/go/v1/usage` (the endpoint OpenCode's docs describe). No token is returned to the page or logged; nothing leaves the machine except those two calls.
- **How (web, `src/usage/index.ts`):** DOM-based like the sub-agent rows; the `contextCollapse` patch in `vite.config.ts` inserts `renderUsage()` before the stats grid and imports the module. Refreshes every 3 minutes while the pane is open, and results are shared across panes.
- **Limits to know:** needs `codex` installed (searched in Homebrew, `~/.local/bin`, bun, npm and PATH) and an OpenCode sign-in. The Go endpoint is documented but not guaranteed stable. If the OpenCode token expires the card says to use OpenCode once to refresh it; RustyCode does not refresh OAuth tokens itself. A Codex limit mismatch between the usage panel and enforcement has been reported by others (OpenAI community), so treat the numbers as indicative.
- **Verification:** both commands run live on this Mac (OpenAI Session/Week on a Plus plan; Go Session/Week/Month), the block was seen on screen in the lite build and its fold arrow folded it. Not tested: the 90% colour, the error states, the auto-refresh, and the full build on screen.

## D28: "Updated <time>" on the subscription usage block (4 Dec 2026, requested by the user)

- **What:** the usage block's header shows `Updated h:mm AM/PM` beside the fold arrow: the time of the last successful fetch, in the member's own clock format. Empty until the first fetch lands.
- **How:** `draw()` in `overlay/packages/tauri-web/src/usage/index.ts` renders the stamp from `lastFetch`; the existing 3-minute refresh redraws it. No Rust change.
- **Verification:** seen on screen in the 0.1.9 lite and full builds ("Updated 11:55 AM", "Updated 12:40 PM"); the fold arrow still folded the block. On 4 Dec the stamp was watched ticking by itself with the pane left open: 3:14 PM, then 3:17 PM. Also seen on 4 Dec: the OpenAI Session bar in orange-red at 91% (the 90% colour). Error states: with an empty fake home the two commands return `Sign in to Codex to see this` and `Sign in to OpenCode to see this` (run through `usage_live`), which the card shows as `Unavailable: <reason>`; the card itself was not seen in that state because the app allows one instance only.

## D29: milestone 3 closed for personal use; signing and auto-update deferred (4 Dec 2026, decided by the user)

- **Done:** the bundled, version-matched CLI (checkpoint 11: 251 MB app, proven to start the service from its own binary) and `docs/UPGRADING.md` (the upgrade steps; steps 3 to 6 dry-run against v2.4.4 with the tree unchanged).
- **Deferred, by the user:** signing and notarization (checkpoint 12). There is no Developer ID identity in the keychain (`security find-identity -v -p codesigning` lists none) and no Apple Developer Program membership. The app stays ad-hoc signed: fine on this Mac; on another Mac Gatekeeper warns and the user has to right-click then Open. Revisit when there is an account; the plan's checkpoint 12 steps stand as written.
- **Skipped on purpose:** the in-app updater (checkpoint 13). The plan recommends skipping it for personal use; updating is `docs/UPGRADING.md` plus a release.
- **Noted:** the plan's text still says the pin is 2.4.3; the real pin is v2.4.4 (`upstream.lock`). A newer CLI package, 2.4.5, exists; not adopted, the pin stays until there is a reason to move.

## D30: Context pane opens after the first message of a new session (6 Dec 2026, requested by the user)

- **What:** when the first message is submitted from a new-session draft, the right-hand Context pane opens by itself. Only the first message: a pane the user closed stays closed on follow-ups, and an already-open pane is left alone. No setting; always on.
- **How:** build-time patch `autoContext` in `overlay/packages/tauri-web/vite.config.ts` (anchors fail the build if they stop matching exactly once). `tabs.tsx` marks the new session id in a global set when a draft becomes a session; `context/indicator.tsx` runs an effect that, on seeing a marked id, removes it and calls `viewContext()`.
- **Verification:** seen on screen in the lite build: "Hello world" opened the pane with Subscription usage and session details; after closing it, a follow-up ("Try again") left it closed. NOT tested: a first submit that fails and rolls back to a draft (the pane might open for nothing); full build not click-tested.

## D31: the auto-opened Context pane starts at 28% of the window (6 Dec 2026, requested by the user)

- **What:** when D30's automatic open fires, the pane takes 28% of the window width (about 534 pt on the member's window, from his reference screenshot `width.png`; floor 320 px). "Same share" was the member's choice over a fixed width. Once, on that open only; a later drag of the divider is his and wins.
- **How:** `autoContext` in `overlay/packages/tauri-web/vite.config.ts` gained a third file: `runtime/plugin/side-region.tsx` gets an effect that, once the pane is open for a marked session, sets the chat panel width to row width less 8 px less 28% of `window.innerWidth` (`view().session.resize`). The Context ring's effect marks the session on `globalThis.__rustycodeAutoWidth`. Anchors fail the build if they stop matching once.
- **Verification:** member tested the lite build and said ship. Not tested by me: other window sizes, a very narrow window (floors apply).

## D32: the Context pane is capped at 28% of the window (8 Dec 2026, reported by the user)

- **Symptom:** the Context pane took about 56% of a 1512 pt window, with the chat squeezed to its 400 px minimum, and sessions kept that width afterwards.
- **Cause:** D31 took `root()?.parentElement` as the pane row. It is the pane's own wrapper, so 28% was subtracted from the pane's width instead of the row's, and the result was saved for the session.
- **Fix:** replaces D31's one-off resize. The user's rule is "no more than 28%", so the Context panel declares `maxShare: 0.28` and `session/screen-layout.ts` caps its width with it: every session, however the pane was opened, and on window resize. A drag can make it narrower, never wider. Below about 1140 pt the 320 px floor wins.
- **Verification:** debug build on screen at 1512 pt: 425 pt (28.1%) on two sessions that existed before the fix and after a new first message; still 28% after shrinking the window to 1280 pt and back; a drag narrows it and a drag wider stops at 28%. Not tested: the release build, other side panels (they are not capped by design).

## D33: desktop pet, checkpoint 1: the window works; hidden-page timers run at about 2 seconds (15 Dec 2026)

- **What:** a native non-activating `NSPanel` (`src-tauri/src/pet/panel.rs`) with a debug-only placeholder (`RUSTYCODE_PET_DEMO=1`) and hidden-page probe (`RUSTYCODE_PET_PROBE=default|live|create`), run in the isolated "RustyCode Pet Test" (`scripts/pet-test-app.sh`, scripted model `scripts/pet-fake-model.ts`). Nothing is visible to a normal user yet.
- **Gate, on macOS 27.3:**
  1. Typing in TextEdit while the placeholder changes state: passed, no character lost, TextEdit stayed in front.
  2. Drag: passed, TextEdit stayed active.
  3. Transparent corner: passed, the click did not reach the panel.
  4. First click on the body: passed.
  5. Right-click and Control-click menu, and dismissing it: passed, RustyCode never became active. While the menu is open it holds the keyboard, as any context menu does.
  6. Over another app's full-screen window (its own Space): passed.
  7. Main window closed with the red button: passed, the placeholder stayed. Closing within 10 s of launch brings the window back (the existing safety net in `window.rs`; Task 3.2 fixes it).
  8. Hidden page: the page never slept, and after 10 minutes hidden a permission request reached `ShellNotify` about 1 s after it was sent. **The timer line was missed:** the 1 s probe ran about every 2 s (longest gap 2.19 s) against a limit of 2 s. `live` (policy 0 -> 2) and `create` (throttling disabled) showed the same rhythm, so neither is worth its cost. `default` ran 10 minutes; `create` about 4; `live` about 1 minute hidden. Switching `live` back off was not observed.
- **Decided (15 Dec, by the user):** accept the 2 s timer and use `default`. Nothing in the feed may depend on a short timer while the window is hidden.
- **Not tested:** macOS 14; a second display; the placeholder under another app's floating window.
- **Known limit (feed, checkpoint 2):** a waiting session older than the newest 50 is seen only once something has loaded it, exactly as in the sidebar.

### D33 live loop (15 Dec, Task 3.4, test app with the fake model, macOS 27.3)
- **1-3, job, permission, finish:** working pose, `!` badge, click lands on the exact session, nothing approved by the pet, one hop after the user answered.
- **4, window closed:** a click on the pet reopens the window on the waiting session.
- **5, two waiting:** the older opens first, the count drops as each is answered; a question shows `?`.
- **6, interrupt and failure:** no hop after an interrupt; a failure slumps and opening the session clears it; failure then success in one session hops and stops slumping.
- **7, sub-agent:** the click lands on the parent with the request visible.
- **8, hidden 10 minutes:** fired 07:10:58.66, badge logged 07:10:59 (within the 2 s limit).
- **9, layouts:** passed in Top tabs, Inbox, and with the sidebar closed. Side tabs not tried.
- **Behaviour to know:** with nothing needing the user, a click on the pet opens the oldest running session (the reducer table); only View > Go to Session That Needs You is limited to waiting or failed.


### D33 closing pass, unattended half (15 Dec, Task 4.3)
- Relaunch keeps mode and position. View > Reload clears the state and the new page reports again.
- Test service killed under a running job: the pet dropped to Idle, the app restarted the service within seconds, the pet showed Work again and hopped once when the job really finished. No false hop. The "not connected" label was too brief to see.
- The pet is exposed to accessibility as a button with its sentence as the label, and an accessibility press works as a click. VoiceOver itself not tried.
- Hand checks, done by the user on 16 Dec and reported as "All passed": light and dark wallpaper, Reduce Motion, display scaling, sleep and wake, unplugging a display, VoiceOver.
- Still not tried: macOS 14, the Side tabs layout.

## D34: v0.1.13 ships the desktop pet (16 Dec 2026, requested by the user)

- **What:** the pet from D33 is in a release; it is off by default (View > Desktop Pet), so nothing changes for anyone until they turn it on.
- **Tested:** hand checks passed (see D33). Not tried: macOS 14, the Side tabs layout. The built-in self-test was not run for this release because it needs the daily app quit.
