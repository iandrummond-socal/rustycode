# Side panel buttons work on every session

Source: D26, the `sharedSidePanel` patch in `overlay/packages/tauri-web/vite.config.ts`. Fixed in 0.1.7.

## Sub-features

- The context ring, `Session details` and the toggle-review button open the right panel on every session, including ones opened from the Inbox sidebar without a tab.
- "Keep side panel open across sessions" (Settings, General) defaults to on; a value the user set still wins. Opening or closing the panel in one session applies to all.

## How to get to it (user POV)

Pick a recently opened session in the sidebar. In its header, click the context ring (top right, shows a token count), `Session details`, or the review toggle, and the right panel opens or closes.

## Driving it with the harness

1. `bash $S/doctor.sh`; version must be 0.1.7 or later.
2. Open a session that was opened recently (the ones that failed before the fix). `bash $S/shot.sh panel-before`.
3. Click `Toggle session context` (AX handle, verified present). `bash $S/shot.sh panel-after`; the right panel must have opened (or closed) between the two shots. Dump with `ax-dump.swift` to confirm the panel's contents appear or vanish.
4. Switch to a second session; with the shared default the panel stays as it was. Then restore the original open/closed state.

## Gotchas

- Proven by the user on the lite 0.1.7 build, and not re-tested by the author on the full build (D26). A pass on the full build is new evidence worth recording.
- A user who turned off "Keep side panel open across sessions" gets per-tab behaviour; check Settings before calling the shared behaviour broken.
- The same buttons failed in a plain build with no RustyCode patches, so a failure is an upstream matter first (D26), not a regression from sidebar patches.
