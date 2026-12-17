# RustyCode features to verify

One file per user-facing feature RustyCode adds on top of OpenCode's page. Each is written from the user's side. Shared rules live in `../SKILL.md`: one instance only, the user's real sessions are live data, evidence stays in `.verify/evidence/`.

| Feature | File | Safe on the user's live app? |
| --- | --- | --- |
| Sidebar: Working above Recent, sub-agent rows, status dots | [sidebar-status.md](sidebar-status.md) | Read-only |
| Subscription usage block in the Context pane | [subscription-usage.md](subscription-usage.md) | Opens a pane and may fold a block; put both back |
| Raw messages folded in the Context tab | [raw-messages-fold.md](raw-messages-fold.md) | Same: restore the fold |
| Side panel buttons work on every session | [side-panel-buttons.md](side-panel-buttons.md) | Toggles a panel; put it back |
| Select several sessions and archive together | [multiselect-archive.md](multiselect-archive.md) | Writes: throwaway sessions only |
| Desktop pet: floating robot or pill showing job state, click opens the session | [desktop-pet.md](desktop-pet.md) | No: the "RustyCode Pet Test" app only (`scripts/pet-test-app.sh`) |

Not mapped yet: native menus (D14), window position memory, notifications, Finder drops (C12 is still the user's to try), the bundled-CLI full build. Add a file when a change touches one.
