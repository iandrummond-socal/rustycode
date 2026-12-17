# Subscription usage block in the Context pane

Source: D27, D28, `src-tauri/src/usage.rs` (commands `usage_openai`, `usage_go`), `overlay/packages/tauri-web/src/usage/index.ts`.

## Sub-features

- A "Subscription usage" block at the top of the Context pane, folded with an arrow (the choice is remembered).
- One card per provider with bars of percent used and a reset time. OpenAI (via the installed Codex): Session and Week. OpenCode Go: Session, Week and Month.
- A bar turns orange-red at 90% and over.
- An `Updated h:mm AM/PM` stamp in the header, the time of the last successful fetch.
- A source that cannot be read shows `Unavailable: <reason>`, never a stale bar.
- Refreshes every 3 minutes while a Context pane is open (a fresh fetch on open if older than about 90 s).

## How to get to it (user POV)

Open any session, then click the context ring or `Toggle session context` in the session header. The Context tab starts with this block.

## Driving it with the harness

1. `bash $S/doctor.sh`. Note the version: the block exists from 0.1.8, the stamp from 0.1.9.
2. Open the pane: click `Toggle session context` (computer-use `app_ax_find` then `app_click`), or the keyboard route the header shows.
3. `swift $S/ax-dump.swift RustyCode 40 | rg -i 'usage|session|week|month|updated|unavailable|%'` proves the text: provider names, percentages, reset times, the `Updated` stamp.
4. `bash $S/shot.sh usage` and look: bars drawn, the colour of any bar at 90% or over.
5. Refresh proof: note the stamp, wait just over 3 minutes with the pane open, dump again; the stamp must have advanced. Seen once on 4 Dec (3:14 PM then 3:17 PM).
6. Put back what you changed: fold state and the panel as the user had it.

## Gotchas

- Needs `codex` installed and an OpenCode sign-in. With neither, the cards say `Sign in to Codex to see this` and `Sign in to OpenCode to see this`. That path was proven through `usage_live` with an empty fake home, but never seen as a card, because a second instance cannot be launched with that home while the daily app is open.
- If the OpenCode token has expired the Go card reads Unavailable; RustyCode does not refresh the token. Using OpenCode once fixes it. That is not a RustyCode bug.
- The numbers are indicative: the Go endpoint is documented but not guaranteed stable, and Codex limits have been reported to differ from enforcement. Prove what the app shows, never that the number is true.
- The 90% colour was seen once (OpenAI Session at 91% on 4 Dec); do not fake a 90% state.
