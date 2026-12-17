# Select several sessions and archive them together

Source: `overlay/packages/tauri-web/src/multiselect/`. An addition: OpenCode's own app archives one at a time.

## Sub-features

- Cmd-click or Shift-click session cards in the sidebar to select several; a bar appears with Archive and Clear.
- Right-click a selected card and choose Archive.
- Escape or Clear drops the selection.

## How to get to it (user POV)

Sidebar, `Recent` list. Cmd-click one card, then another; the selection bar shows up.

## Driving it with the harness

This feature writes to real data, so only with throwaway sessions you created in this run (title them `verify-throwaway-1`, `-2`), never the user's.

1. `bash $S/doctor.sh`. Create two throwaway sessions with `New session` (Cmd+N) and name them by sending a short first prompt only if the user agreed to a model run; otherwise ask the user for two sessions they are happy to archive.
2. Cmd-click both cards (computer-use `app_click` with `modifiers: cmd`). `bash $S/shot.sh multiselect-bar`: the bar must show.
3. Click Archive. `swift $S/ax-dump.swift RustyCode 40 | rg -n 'verify-throwaway|Archived'`: both titles must be gone from `Recent`.
4. Open the `Archived` group and confirm both are there. Restoring them or deleting them takes the user's yes.
5. Escape path: select two, press Escape, shot: the bar must be gone and nothing archived.

## Gotchas

- Modified clicks through the computer-use tools were not exercised when this file was written; if `modifiers` fails, record it here.
- Never test on the user's own sessions. Archiving is reversible in OpenCode, but a wrong click on a live running session is not harmless.
- The sub-agent rows under Working are not part of selection (D24): they have no select or archive menu.
