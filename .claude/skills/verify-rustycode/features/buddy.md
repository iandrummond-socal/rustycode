# Buddy

Source: D33, the Buddy plan (in the Glitch folder), the `buddyFeed` patch in `overlay/packages/tauri-web/vite.config.ts`.
Code: `src-tauri/src/buddy/` (Rust and AppKit) and `overlay/packages/tauri-web/src/buddy/` (the page's feed).
Not in a release yet (0.1.12 has no Buddy). macOS only.

## Sub-features

- Buddy, a rust-orange robot in a native non-activating panel, floats above other apps on every Space and over full-screen apps.
  Pressing or dragging it never makes RustyCode the active app, and typing in another app loses nothing.
- Poses: idle, work (a session running), wait with a badge (`?` question, `!` permission request, a number when more than one needs the user, `9+` past nine), error (a failure seen live, until the session is opened, re-run or removed), celebrate (one hop when a success leaves nothing waiting, failed or running).
- Click opens the main window on the target: the oldest waiting session, else the oldest failure, else the oldest running one.
  View → Buddy → "Go to Session That Needs You" opens only a waiting or failed session, else just the window.
  Nothing Buddy does approves, answers or dismisses anything; opening a session marks it read, as by hand.
- Modes Off (the default), Compact (a pill with a status dot and a number: sessions needing the user, else running ones) and Buddy, from View → Buddy (check items, plus "Go to Session That Needs You" and Reset Buddy Position) or Buddy's right-click menu (Open RustyCode, Compact or Buddy, Reset Buddy Position, Turn Off Buddy; Compact and Buddy are one toggle item).
- Dragging saves the position (`buddyScreen`, `buddyX`, `buddyY` in `settings.json`), and the mode is saved as `buddyMode` (`off`, `compact` or `buddy`). Writes use the Buddy keys and the value `buddy`; the legacy `petMode`, `petScreen`, `petX`, `petY` keys and the value `pet` are still read as a fallback when a Buddy key is absent, the Buddy key wins when both exist, and the old keys are never deleted. The position is clamped back on screen when displays change or the Mac wakes, and an unplug does not overwrite the saved spot.
- Closing the main window keeps Buddy; quitting removes it; a page reload resets it to Idle, "RustyCode is not connected", until the new page reports.
- Reduce Motion shows still frames; VoiceOver reads it as a button labelled like "2 sessions need you." and can press it.
  Labels never carry titles, ids or paths.

## How to get to it (user POV)

View → Buddy → Buddy. The robot appears at the lower right of the screen. Start a job, switch to another app, and watch it work; when the job asks for permission, click the robot.

## Driving it with the harness

**Never on the user's daily app.** Turning Buddy on writes `buddyMode` to the daily app's settings, and every scripted job needs the fake model.
Use the isolated test app, "RustyCode Buddy Test", which has its own identifier (`dev.iandrummond.rustycode.buddytest`), data and OpenCode service, and refuses to start if it would reach the daily one.
Its test data and the `tauri.buddytest.conf.json` build config live under `/private/tmp/rustycode-buddy-test`.

1. `bash scripts/build-web.sh && bash scripts/buddy-test-app.sh build`, then `bash scripts/buddy-test-app.sh start` (it also starts `scripts/buddy-fake-model.ts`).
   `bash scripts/buddy-test-app.sh status` shows what runs, the daily app and service process ids, and the log paths.
   Note the daily process ids first and check they are unchanged at the end.
2. In "RustyCode Buddy Test", View → Buddy → Buddy.
3. Send prompts in a session of the test project; the first word picks the fake model's script: `buddy:slow [seconds]`, `buddy:fast`, `buddy:fail [seconds]`, `buddy:approval`, `buddy:question`, `buddy:subagent [script]`, `buddy:help`.
4. Read Buddy's state from the test app's log, not from pixels alone: it logs `buddy: shows <pose>, badge <badge>, attention N, running N, click target: true|false` on each change, and in debug builds `buddy: the page's buddy-open handling: opened|other-feed|unknown-token` after a click.
   Screenshots go in `.verify/evidence/` with `screencapture`; the panel is not part of the main window, so `shot.sh` does not capture it.
5. The full live list is Task 3.4 and Task 4.3 of the plan; record results in D33.
6. `bash scripts/buddy-test-app.sh stop` (add `clean` to delete the test data).

A placeholder without any session is available too: `RUSTYCODE_BUDDY_DEMO=1 bash scripts/buddy-test-app.sh start` steps a circle through the poses every 3 seconds (debug builds only; the real Buddy stays off while it runs).

## Gotchas

- The test app's identifier is `dev.iandrummond.rustycode.buddytest`; aim `app_*` tools at that, never at the daily `dev.iandrummond.rustycode`.
- Never run the recovery dialog's "Restart service" or any `opencode service` command in the test app without the script's four test `XDG_*` variables: it would reach the daily service.
- A hidden main window's timers run about every 2 seconds (D33), so state can lag a hidden page by up to that; more than about 2 seconds is a failure.
- A waiting session older than the newest 50 is seen only once something has loaded it, as in the sidebar (D33 known limit).
- Live proof (D33): run the panel gate, Task 3.4 and the Task 4.3 closing pass, including the user's hand checks, in the Buddy test app on macOS 27.3; also run the checks on macOS 14 and the Side tabs layout if available.
