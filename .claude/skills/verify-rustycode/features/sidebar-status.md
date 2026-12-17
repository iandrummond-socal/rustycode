# Sidebar: Working above Recent, sub-agent rows, status dots

Source: D24 (sub-agents under Working), D25 (status dots), `overlay/packages/tauri-web/src/status/index.ts`, `src/subagents/index.ts`.

## Sub-features

- A Working section sits under New session and above Recent (not in the bottom corner).
- While a session is Working, each busy sub-agent shows as a small indented row beneath it; clicking opens that child.
- A dot at the top right of each session card, keyed on the card's `data-status`: running = blue blinking; blocked on a permission or question = orange-red pulsing ring plus a faint row tint; finished and not yet opened = solid green; failed = solid crimson.

## How to get to it (user POV)

Open the app. The sidebar is on the left; if collapsed, `Toggle sidebar` (button) opens it. Sections read `Working` (only while something runs), `Recent`, `Archived`.

## Driving it with the harness

1. `bash $S/doctor.sh`, then `swift $S/ax-dump.swift RustyCode 40 | rg -n 'Recent|Working|Archived'` proves the sections exist and their order (Working before Recent). Verified live on 0.1.9: `Recent` and `Archived` groups present.
2. `bash $S/shot.sh sidebar` and look at the left column. Dots are colour, so only the screenshot proves them, never the AX text.
3. To see a state you need a real session in it. Running or blocked: start a throwaway session and give it a prompt that makes it ask a permission. Done-not-opened: let a throwaway session finish while another is open. Failed: only if one exists; do not engineer a failure.

## Gotchas

- macOS Reduce Motion is on for the user. The running dot keeps an opacity blink under it (0.1.6); the outward ring becomes the same slow blink. A still screenshot cannot show a blink; take two a second apart.
- Colours blue, orange-red, green and crimson were never seen by the author when shipped (D25). The first proof that sees one should record it here.
- Reading is safe on the live app. Producing a Working or blocked state starts a real model run and may use the user's subscription: ask first.
