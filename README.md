# RustyCode

OpenCode's desktop app, rebuilt as a small native Mac app.

RustyCode shows OpenCode's own interface in the Mac's built-in web view, inside a Rust shell made with [Tauri](https://tauri.app), instead of shipping a copy of Chrome. It opens in about half a second and the app is **30 MB**, or **251 MB** with the OpenCode command-line tool bundled (OpenCode's own Mac app is 755 MB). It shares the same background service as OpenCode, so sessions, projects and settings carry over.

> **Status: early, used daily by its author. A personal project, shared as-is: no support is promised.** Apple Silicon Macs on macOS 14 or later only. No Linux or Windows version is planned for now. This is an independent project, **not affiliated with or endorsed by OpenCode**.

## What you get

- OpenCode's interface as it is, with the name, logo and icon changed to RustyCode.
- **Select several sessions and archive them together:** Cmd-click or Shift-click cards in the sidebar, then click Archive in the bar that appears (or right-click and choose Archive). Escape or Clear drops the selection. This is an addition: OpenCode's own app archives one at a time.
- **Raw messages folded:** the Context tab starts with its "Raw messages" list folded behind a heading you click to open. It remembers how you left it.
- **Working above Recent:** the sidebar's Working section sits under New session, above Recent, instead of in the bottom corner.
- **Sub-agents under Working:** while a session is Working, each of its busy sub-agents shows as a small row beneath it; click to open it.
- **Status dots:** a blinking blue dot while a session runs, a pulsing orange-red dot and a faint row tint when it is blocked on a permission or question, a solid green dot when it has finished and you haven't opened it, a crimson dot when it failed.
- **Subscription usage:** the Context pane starts with how much of your OpenAI (Codex) and OpenCode Go limits are used, as bars with reset times (needs Codex installed and an OpenCode sign-in; folds away with the arrow, and shows when it was last updated).
- **Context pane opens by itself:** after you send the first message of a new session, the Context pane opens on its own. Close it and it stays closed for follow-ups. It is never wider than 28% of the window.
- **Side panel buttons work everywhere:** the context ring, session details and toggle review buttons open the right panel on every session; the side panel now stays open across sessions by default (Settings → General turns that off).
- **Buddy (new in 0.1.13; off by default):** a small rust-orange robot floats above your other apps while RustyCode runs, on every Space and over full-screen apps.
  It idles, works while a session runs, waits with a badge when a session needs you (`?` for a question, `!` for a permission request, a number when more than one needs you), droops when a job fails, and hops once when the last job finishes.
  Clicking it brings RustyCode forward on the session that needs you (or, when none does, the oldest running one); it never approves, answers or dismisses anything.
  Turn it on in **View → Buddy**: Buddy shows the robot, Compact shows a small status pill instead, Off removes it.
  Drag it anywhere and it keeps that spot; right-click it for its own menu.
  Closing the window keeps it, and quitting RustyCode removes it.
  While it is on, it reads session state from your OpenCode service the way the Inbox sidebar does, and talks to nothing new.
  macOS only, like the rest of the app.
  The robot is original art drawn for RustyCode (`scripts/make-buddy.swift`) and is MIT licensed like the rest of this repository.
- **Token saving (new in 0.1.14):** the Context pane shows how much of the last reply came from cache, and about how many tokens switching model would re-read without it. **Hand off** starts a new session on a model you pick, carrying a trimmed history chosen by code within a small budget; anything left out is listed by ID so the new session can fetch it if it needs it. The old session is left as it was.
- A native menu bar, a window that remembers its size and place, notifications, drag-and-drop of files from Finder, and links that open in your browser.
- Closing the window hides it (the Dock icon reopens it), and the background service keeps running unless you turn that off.
- Release builds carry OpenCode's command-line tool inside the app, so nothing else needs installing.

## What is different from OpenCode's own app

- **SSH servers are not available.** The built-in SSH plugin needs OpenCode's Electron-side plugin manager.
- **No built-in Word, Excel or PowerPoint previews** (they were about 35 MB of engines).
- **No automatic updates.** Download a new release to update.
- **Menus are in English.** The interface keeps all 63 of OpenCode's languages.
- **Pinch to zoom is off by default and has not been tested on a trackpad.**

## Install

1. Download one of these from the releases page and unzip it:
   - **`RustyCode-<version>-lite-macos-arm64.zip`** (about 17 MB): uses the OpenCode command-line tool you already have installed. It must be **version 2.4.x** (this release works with 2.4.3 and 2.4.4); with another version the app shows a message on first launch.
   - **`RustyCode-<version>-macos-arm64.zip`** (about 128 MB): has the OpenCode command-line tool inside, so nothing else is needed.
2. Drag `RustyCode.app` into your Applications folder.
3. **The first time you open it, macOS will refuse**, because the app is not signed with an Apple Developer ID. To allow it, once:
   - try to open the app, then go to **System Settings → Privacy & Security**, scroll down and click **Open Anyway**; or
   - in Terminal: `xattr -dr com.apple.quarantine /Applications/RustyCode.app`

If you would rather not trust a download, build it yourself (below); an app built on your own Mac opens without any warning.

## Build it yourself

You need an Apple Silicon Mac, [Rust](https://rustup.rs), [Bun](https://bun.sh), git, and the Xcode command-line tools.

```bash
cargo install tauri-cli --version "^2" --locked
bash scripts/fetch-upstream.sh   # downloads OpenCode at the pinned version (see upstream.lock) and prepares the page
bash scripts/build-release.sh    # builds the page, fetches the matching CLI, and builds RustyCode.app
# or: bash scripts/build-release.sh lite   (small app that uses the OpenCode CLI already installed)
```

The app appears in `src-tauri/target/release/bundle/macos/`. To check it: `bash scripts/selftest.sh` runs the app in a test mode and prints a pass or fail for each of its checks.

## How it works

- **The page is OpenCode's own.** `scripts/fetch-upstream.sh` downloads OpenCode at the version in `upstream.lock` into `vendor/` (not stored in this repository) and applies one small patch.
- **A transport swap.** OpenCode's page talks to its Electron host through a message channel. `overlay/packages/tauri-web/` replaces that channel with Tauri's, so the page itself needs no changes.
- **Branding at build time.** The logo, wordmark and interface text are swapped while building (see `overlay/packages/tauri-web/vite.config.ts`), so nothing under `vendor/` is edited.
- **The shell** (`src-tauri/src/`) answers the page's native requests: windows, menus, files, notifications, and finding or starting the shared OpenCode service.
- `docs/BRIDGE_INVENTORY.md` lists every native call the page can make and how each is handled; `docs/DECISIONS.md` records why things are the way they are; `docs/MEASUREMENTS.md` has the numbers behind the claims above.

## Licence

MIT, see [LICENSE](LICENSE). RustyCode builds on [OpenCode](https://opencode.ai) (MIT) and Tauri; see [NOTICE.md](NOTICE.md).
