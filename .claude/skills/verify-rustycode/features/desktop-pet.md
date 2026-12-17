# Desktop pet

Source: D33, plan `plans/rustycode-desktop-pet.md` (in the Glitch folder), the `petFeed` patch in `overlay/packages/tauri-web/vite.config.ts`.
Code: `src-tauri/src/pet/` (Rust and AppKit) and `overlay/packages/tauri-web/src/pet/` (the page's feed).
Not in a release yet (0.1.12 has no pet). macOS only.

## Sub-features

- Ember, a rust-orange robot in a native non-activating panel, floats above other apps on every Space and over full-screen apps.
  Pressing or dragging it never makes RustyCode the active app, and typing in another app loses nothing.
- Poses: idle, work (a session running), wait with a badge (`?` question, `!` permission request, a number when more than one needs the user, `9+` past nine), error (a failure seen live, until the session is opened, re-run or removed), celebrate (one hop when a success leaves nothing waiting, failed or running).
- Click opens the main window on the target: the oldest waiting session, else the oldest failure, else the oldest running one.
  View → Desktop Pet → "Go to Session That Needs You" opens only a waiting or failed session, else just the window.
  Nothing the pet does approves, answers or dismisses anything; opening a session marks it read, as by hand.
- Modes Off (the default), Compact (a pill with a status dot and a number: sessions needing the user, else running ones) and Pet, from View → Desktop Pet (check items) or the pet's right-click menu (Open RustyCode, Compact or Pet, Reset Position, Turn Off Pet).
- Dragging saves the position (`petScreen`, `petX`, `petY` in `settings.json`); it is clamped back on screen when displays change or the Mac wakes, and an unplug does not overwrite the saved spot.
- Closing the main window keeps the pet; quitting removes it; a page reload resets it to Idle, "RustyCode is not connected", until the new page reports.
- Reduce Motion shows still frames; VoiceOver reads it as a button labelled like "2 sessions need you." and can press it.
  Labels never carry titles, ids or paths.

## How to get to it (user POV)

View → Desktop Pet → Pet. The robot appears at the lower right of the screen. Start a job, switch to another app, and watch it work; when the job asks for permission, click the robot.

## Driving it with the harness

**Never on the user's daily app.** Turning the pet on writes `petMode` to the daily app's settings, and every scripted job needs the fake model.
Use the isolated test app, which has its own identifier, data and OpenCode service, and refuses to start if it would reach the daily one:

1. `bash scripts/build-web.sh && bash scripts/pet-test-app.sh build`, then `bash scripts/pet-test-app.sh start` (it also starts `scripts/pet-fake-model.ts`).
   `bash scripts/pet-test-app.sh status` shows what runs, the daily app and service process ids, and the log paths.
   Note the daily process ids first and check they are unchanged at the end.
2. In "RustyCode Pet Test", View → Desktop Pet → Pet.
3. Send prompts in a session of the test project; the first word picks the fake model's script: `pet:slow [seconds]`, `pet:fast`, `pet:fail [seconds]`, `pet:approval`, `pet:question`, `pet:subagent [script]`, `pet:help`.
4. Read the pet's state from the test app's log, not from pixels alone: it logs `pet: shows <pose>, badge <badge>, attention N, running N, click target: true|false` on each change, and in debug builds `pet: the page's pet-open handling: opened|other-feed|unknown-token` after a click.
   Screenshots go in `.verify/evidence/` with `screencapture`; the panel is not part of the main window, so `shot.sh` does not capture it.
5. The full live list is Task 3.4 and Task 4.3 of the plan; record results in D33.
6. `bash scripts/pet-test-app.sh stop` (add `clean` to delete the test data).

A placeholder without any session is available too: `RUSTYCODE_PET_DEMO=1 bash scripts/pet-test-app.sh start` steps a circle through the poses every 3 seconds (debug builds only; the real pet stays off while it runs).

## Gotchas

- The test app's identifier is `dev.iandrummond.rustycode.pettest`; aim `app_*` tools at that, never at the daily `dev.iandrummond.rustycode`.
- Never run the recovery dialog's "Restart service" or any `opencode service` command in the test app without the script's four test `XDG_*` variables: it would reach the daily service.
- A hidden main window's timers run about every 2 seconds (D33), so state can lag a hidden page by up to that; more than about 2 seconds is a failure.
- A waiting session older than the newest 50 is seen only once something has loaded it, as in the sidebar (D33 known limit).
- Live proof (D33): the panel gate, Task 3.4 and the Task 4.3 closing pass, including the user's hand checks, on macOS 27.3. Not tested: macOS 14, the Side tabs layout.
