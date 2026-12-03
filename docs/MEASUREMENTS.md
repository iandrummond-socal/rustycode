# Measurements

Launch time is from `open` to the first on-screen window of at least 400x300 (window list polled every 20 ms), median of 5. Memory is the total resident size of the app and its WebKit helpers 60 s after launch. The OpenCode service was already running for every row.

| App | Label | Version | Date | Median launch to window (ms) | Runs (ms) | Memory (MB) | Processes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| OpenCode Tauri | tauri | 0.1.0 | 2026-12-02 | 410 | 1408 410 391 414 405 | 367 | 4 |
| OpenCode | electron | 2.4.4 | 2026-12-02 | 395 | 478 414 395 384 343 | 607 | 5 |

## Launch to usable (prompt box on screen)

The table above times the first window, which looks the same whether the app has loaded or is still on the logo; it hid a 20 s startup wait in RustyCode (fixed, D18). These rows time `open` to the chat prompt box appearing (`scripts/ready-wait.swift`, accessibility tree polled every 50 ms), 5 runs, the OpenCode service already running.

| App | Version | Date | Median launch to usable (ms) | Runs (ms) |
| --- | --- | --- | --- | --- |
| RustyCode | 0.1.0 | 2026-12-02 | 546 | 558 536 531 546 562 |
| OpenCode (Electron) | 2.4.4 | 2026-12-02 | 676 | 898 676 679 663 658 |

## App size

| App | Size on disk | What is in it |
| --- | --- | --- |
| RustyCode.app, no CLI | 30 MB | the shell and the page |
| RustyCode.app, bundled CLI (CP11) | 251 MB | 31 MB shell and page, 231 MB pinned OpenCode CLI 2.4.4 |
| OpenCode.app (Electron) | 755 MB | 286 MB Electron, 243 MB page bundle, 221 MB CLI |

Proof the bundled CLI is used (2 Dec 2026): with the shared service stopped, RustyCode started it from `RustyCode.app/Contents/MacOS/opencode-cli serve --service`, and the window was usable in 1193 ms including that cold start.
