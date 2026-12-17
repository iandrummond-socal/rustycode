---
name: verify-rustycode
description: Drive the real RustyCode Mac app (Tauri shell around OpenCode's web UI) the way a user does, and capture proof. Use to confirm a RustyCode change works on screen, to screenshot the app, or to check a feature in features/. macOS only, Apple Silicon.
---

# Verify RustyCode

RustyCode is a Tauri 2 shell that shows OpenCode's own page in macOS's WKWebView. Tauri WebDriver does not exist on macOS (DECISIONS D4), so the app is driven from outside: accessibility (AX) to read it, `screencapture` to see it, and the computer-use `app_*` tools to click and type.

**The one rule that shapes everything here: there is exactly one RustyCode, and it is the user's daily app.** The shell uses `tauri_plugin_single_instance` (`src-tauri/src/lib.rs`), so a second launch only focuses the first. It also shares one background `opencode-cli serve --service` with OpenCode.app, so quitting with "keep running" off stops the service for both. Therefore:

- Never launch a second copy, never quit the user's app, never kill the service. Verifying means driving the instance that is already up, and changing the user's real sessions only when the feature file says it is safe.
- Anything that writes (archive, new session, send a prompt, settings) touches real data. Do it on a throwaway session you created, and say so in the proof.

Read `docs/DECISIONS.md` D13, D24 to D28 and D29 for the history behind these notes. All paths below are from the repo root; `S=.claude/skills/verify-rustycode/scripts`.

## Launch

The app is usually already up. Check first:

```bash
bash $S/doctor.sh
```

If it says not running, start the installed copy and wait for a usable window (cold start shows the OpenCode logo for about 20 s, D13):

```bash
open ~/Applications/RustyCode.app
t0=$(date +%s); swift scripts/ready-wait.swift RustyCode $t0 90   # prints ms until the "Prompt" box exists; "timeout" = not usable
```

Ready means the prompt box exists (`ready-wait.swift`), not just that a window does. To verify unreleased code, build a real bundle (the bare debug binary has no app identity, so `app_*` tools cannot target it, D13), but only when the user has quit their daily app and says so:

```bash
bash scripts/build-web.sh && bash scripts/tauri.sh build --debug --bundles app   # output: src-tauri/target/debug/bundle/macos/RustyCode.app
```

For the page-to-shell bridge (not the UI), `bash scripts/selftest.sh` builds a self-test build, runs it, and prints pass or fail per check (S0 to S6 and on). It was last run on 2 Dec; it runs the bare binary, so the single-instance plugin may stop it while the daily app is open. Not re-proven in this skill.

## Doctor

```bash
bash $S/doctor.sh      # read-only; exit 0 = one instance, version matches source, visible window
```

It prints: pid, path, version against `src-tauri/tauri.conf.json`, bundle id (`dev.iandrummond.rustycode`), whether the shared service is up, the window id and size, and whether this terminal is trusted for Accessibility. Run it first whenever anything looks off. A FAIL on the window line usually means the red button hid it (click the Dock icon, or `open ~/Applications/RustyCode.app`) or it is on another Space.

## Drive

Read (no clicks, no permission beyond Accessibility for the terminal):

```bash
swift $S/ax-dump.swift RustyCode 40        # the window's text, indented by depth: "<role> | <label>"
bash  $S/shot.sh <label>                   # window-only PNG into .verify/evidence/, prints the path
```

Stable handles seen in a live dump on 0.1.9 (prefer these over coordinates): buttons `Toggle sidebar`, `Search sessions`, `New session`, `Toggle session context`; checkboxes `Home`, `Automations`; popups `Session details`, `More options`; groups `Recent`, `Archived`; session cards are buttons labelled `<letter> <title> <project> <age>`; the page's `AXWebArea` title is `<session title> · RustyCode`.

Click and type: use the computer-use tools against the bundle id `dev.iandrummond.rustycode` (`request_access` first; `app_ax_find` for a handle, `app_click`, `app_key`). Native shortcuts verified live in D14: Cmd+, Settings, Cmd+N New Session, Cmd+= and Cmd+0 zoom. Clicking through these tools was not exercised when this skill was generated; the first run that clicks should confirm one handle works and record it in that feature's Gotchas.

If AX returns only the window frame and no web content, the AXManualAccessibility switch did not take; run `ax-dump.swift` again once.

## Evidence

Proof for a change is: the action, then the resulting state, in the real app.

- A screenshot after each step, `bash $S/shot.sh <step-name>`. Look at it; do not trust that it saved.
- The AX text for anything the page claims in words (a version, a time, a count): `swift $S/ax-dump.swift | rg '<text>'`.
- For side effects (a session archived, a setting kept), re-read after the action and after a relaunch only if the user agreed to a restart. Settings live under `~/Library/Application Support/dev.iandrummond.rustycode`.
- Say which build you saw (`doctor.sh` prints it) and that it was the user's live app.

Evidence goes to `.verify/evidence/` (git-ignored on purpose). The shots show real session titles, and `scripts/export-public.sh` publishes every tracked file. Never commit evidence and never paste a screenshot into a tracked doc; describe it instead.

State what you did not see. D25 and D27 both record colours and error states "not seen by me"; keep that honesty.

## Cleanup

Nothing in this skill starts a process, so cleanup is usually empty. If you launched the app or a build yourself:

- Stop only the pid you recorded (`pgrep -f 'RustyCode\.app/Contents/MacOS/rustycode$'` before and after). Do not quit by bundle id; a quit can relaunch under a new process (lesson of 4 Dec).
- Never touch `opencode-cli serve --service` or `opencode-pty`; OpenCode.app shares them.
- Put back anything you changed in the user's app (a fold, a panel, a setting), and remove throwaway sessions you made only with the user's yes.
- Leave `.verify/evidence/` alone.

## Helpers

| Script | What it does | Invocation |
| --- | --- | --- |
| `scripts/doctor.sh` | read-only health check, exit 0 when drivable | `bash $S/doctor.sh` |
| `scripts/shot.sh` | window-only screenshot to `.verify/evidence/` | `bash $S/shot.sh <label>` |
| `scripts/ax-dump.swift` | the window's accessibility text, read-only | `swift $S/ax-dump.swift RustyCode 40` |
| `scripts/window-info.swift` | `<window id> <w>x<h> <x>,<y>` or exit 1 | `swift $S/window-info.swift RustyCode` |

Existing project scripts worth reusing: `scripts/ready-wait.swift` (usable-window wait), `scripts/window-wait.swift` (first window wait), `scripts/selftest.sh` (bridge checks).

## Features

`features/README.md` indexes what a user can do and how to prove each. Cover the feature your change touches; if a change affects the page globally, run the doctor and the sidebar feature at least.
