# Raw messages folded in the Context tab

Source: D21-era `contextCollapse` patch in `overlay/packages/tauri-web/vite.config.ts` (it edits `packages/gui-plugins/src/context/tab.tsx`); `localStorage` key `rustycode.rawMessages`.

## Sub-features

- The Context tab's "Raw messages" list starts folded behind a heading that has an arrow and the message count.
- The list only renders while open, and the choice is remembered.
- Export session is unchanged.

## How to get to it (user POV)

Open a session, open the Context pane (`Toggle session context`), scroll below the stats grid to the Raw messages heading.

## Driving it with the harness

1. `bash $S/doctor.sh`, open the Context pane as in `subscription-usage.md`.
2. `swift $S/ax-dump.swift RustyCode 40 | rg -i 'raw messages'` proves the heading is there with a count. With it folded, none of the individual message bodies should appear after it in the dump.
3. Click the heading (`app_ax_find 'Raw messages'`, `app_click`), dump again: message entries now appear. Shot both states: `bash $S/shot.sh raw-folded`, `bash $S/shot.sh raw-open`.
4. Fold it again so the user's state is as you found it.

## Gotchas

- The state is per app, kept in `localStorage`, so it survives a relaunch. The default is folded; a first-ever open must be folded.
- If the patch anchors stop matching, the build fails loudly (D21 rule), so a built app that shows an unfolded list means an old build.
