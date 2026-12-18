import path from "node:path"
import { fileURLToPath } from "node:url"
import { readFileSync } from "node:fs"
import { defineConfig, type Plugin } from "vite"

const here = path.dirname(fileURLToPath(import.meta.url))
const workspaceRoot = path.resolve(here, "../../../..")

// upstream.lock is shell-sourceable; read EXPECTED_CLI_VERSION from it.
const version = /^EXPECTED_CLI_VERSION=(.+)$/m.exec(readFileSync(path.join(workspaceRoot, "upstream.lock"), "utf8"))?.[1]?.trim()
if (!version) throw new Error("EXPECTED_CLI_VERSION missing from upstream.lock")

const appPlugin = (await import("@opencode/app/vite")).default

// Copied from upstream electron.vite.config.ts: every module the entry reaches statically lands in one chunk.
const initialGraph = new Set<string>()

const initialChunk: Plugin = {
  name: "opencode-tauri:initial-chunk",
  renderStart() {
    const entries = [...this.getModuleIds()].filter((id) => this.getModuleInfo(id)?.isEntry && !id.endsWith("/src/selftest.ts"))
    initialGraph.clear()
    entries.forEach((id) => initialGraph.add(id))

    for (const id of initialGraph) this.getModuleInfo(id)?.importedIds.forEach((imported) => initialGraph.add(imported))
  },
}

// Swap upstream's MessagePort client for the Tauri one, without touching any renderer file.
const redirectIpcClient = (): Plugin => ({
  name: "opencode-tauri:redirect-ipc-client",
  enforce: "pre",
  async resolveId(source, importer, options) {
    const resolved = await this.resolve(source, importer, { ...options, skipSelf: true })
    if (resolved && resolved.id.endsWith("/packages/desktop/src/renderer/ipc-client.ts"))
      return path.join(here, "src/ipc-client-tauri.ts")
    return null
  },
})

// RustyCode branding, applied while building, so nothing under vendor/ is edited.
// 1. The logo and the new-session wordmark are replaced by our own components.
const brandModules: Record<string, string> = {
  "/packages/ui/src/components/logo.tsx": path.join(here, "src/brand/logo.tsx"),
  "/packages/app/src/new-session/wordmark.tsx": path.join(here, "src/brand/wordmark.tsx"),
  "/packages/gui-plugins/src/microsoft-office/renderer.tsx": path.join(here, "src/brand/no-office.ts"),
}
const redirectBrand = (): Plugin => ({
  name: "opencode-tauri:redirect-brand",
  enforce: "pre",
  async resolveId(source, importer, options) {
    if (importer && importer.startsWith(path.join(here, "src/brand/"))) return null
    const resolved = await this.resolve(source, importer, { ...options, skipSelf: true })
    if (!resolved) return null
    const hit = Object.keys(brandModules).find((suffix) => resolved.id.endsWith(suffix))
    return hit ? brandModules[hit] : null
  },
})

// 2. Words the user reads say RustyCode. What stays OpenCode: its paid and account products (Go, Zen, Free, Console,
// Black, Enterprise), the sign-in and usage screens that talk to that account, and anything lowercase (the command,
// URLs, paths).
const TEXT_FILES = [
  "/i18n/",
  "/packages/nav-menus/src/index.ts",
  "/packages/ui/src/components/favicon.tsx",
  "/packages/ui/src/theme/context.tsx",
  "/packages/ui/src/context/highlight-theme.tsx",
  "/packages/app/src/servers/connect/screen.tsx",
  "/packages/app/src/shell/shell.tsx",
  "/packages/app/src/session/route.tsx",
  "/packages/app/src/app.tsx",
  "/packages/app/src/shell/titlebar/windows-menu.tsx",
]
const ACCOUNT_KEYS = /"(?:provider\.connect\.(?:opencode|console)|usage\.|settings\.extensions\.console)/
const rebrandText = (code: string) => {
  let carry = false
  return code
    .split("\n")
    .map((line) => {
      const keep = carry || ACCOUNT_KEYS.test(line)
      // A key whose value sits on the next line carries its protection down to that line.
      carry = !carry && keep && /:\s*$/.test(line)
      return keep ? line : line.replace(/\bOpenCode\b(?! (?:Go|Zen|Free|Console|Black|Enterprise)\b)/g, "RustyCode")
    })
    .join("\n")
}
const rebrand = (): Plugin => ({
  name: "opencode-tauri:rebrand-text",
  enforce: "pre",
  transform(code, id) {
    const file = id.split("?")[0]
    if (file.includes("/node_modules/") || !TEXT_FILES.some((f) => file.includes(f))) return null
    const out = rebrandText(code)
    return out === code ? null : { code: out, map: null }
  },
  transformIndexHtml: (html) => rebrandText(html),
})

// 3. Select several sidebar sessions (Cmd click, Shift click) and archive them together. The sidebar's session cards
// (InboxSessionCard) are patched while building; the behaviour is in src/multiselect/. Each anchor must match exactly
// once, so an upstream change to that code fails the build loudly instead of silently dropping the feature.
const MULTISELECT_FILE = "/packages/app/src/shell/titlebar/inbox.tsx"
const MULTISELECT_PATCHES: [string, string][] = [
  [
    "  const navigation = useContext(InboxNavigation)\n  const id = createUniqueId()\n\n  const status = () => props.status",
    "  const navigation = useContext(InboxNavigation)\n  const id = createUniqueId()\n  multiRegister(() => props.focusKey ?? id, () => props.onArchive)\n\n  const status = () => props.status",
  ],
  [
    "        data-focus-key={props.focusKey}\n        data-roving\n",
    '        data-focus-key={props.focusKey}\n        data-session-key={props.focusKey ?? id}\n        data-multi-selected={multiSelected(props.focusKey ?? id) ? "" : undefined}\n        data-roving\n',
  ],
  [
    '<Menu.Item onSelect={props.onArchive}>{language.t("common.archive")}</Menu.Item>',
    '<Menu.Item onSelect={() => multiArchive(props.focusKey ?? id, props.onArchive)}>{language.t("common.archive")}</Menu.Item>',
  ],
]
const multiselect = (): Plugin => ({
  name: "opencode-tauri:multiselect",
  enforce: "pre",
  transform(code, id) {
    const file = id.split("?")[0]
    if (!file.endsWith(MULTISELECT_FILE)) return null
    let out = code
    for (const [from, to] of MULTISELECT_PATCHES) {
      if (out.split(from).length !== 2) throw new Error(`multiselect: expected one match in ${MULTISELECT_FILE} for: ${from.slice(0, 60)}...`)
      out = out.replace(from, () => to)
    }
    const mod = JSON.stringify(path.join(here, "src/multiselect/index.ts"))
    return { code: `import { multiRegister, multiSelected, multiArchive } from ${mod}\n${out}`, map: null }
  },
})

// 4. The Context tab's "Raw messages" list is long and rarely useful, so it starts folded behind a clickable heading
// (arrow plus count). The choice is remembered. Same rule as above: each anchor must match exactly once.
const CONTEXT_FILE = "/packages/gui-plugins/src/context/tab.tsx"
const CONTEXT_PATCHES: [string, string][] = [
  [
    '<div class="text-12-regular text-text-weak">{ctx.t("rawMessages.title")}</div>',
    `<button
              type="button"
              class="flex items-center gap-1.5 text-12-regular text-text-weak hover:text-text-base cursor-pointer"
              aria-expanded={rawOpen()}
              onClick={toggleRaw}
            >
              <svg viewBox="0 0 20 20" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" style={{ transform: rawOpen() ? "rotate(90deg)" : "none", transition: "transform .12s" }}><path d="M7 4l6 6-6 6" /></svg>
              <span>{ctx.t("rawMessages.title")}</span>
              <span class="text-text-weaker">({messages().length})</span>
            </button>`,
  ],
  [
    '<div class="grid grid-cols-1 @[32rem]:grid-cols-2 gap-4">',
    '{renderUsage()}\n        <div class="grid grid-cols-1 @[32rem]:grid-cols-2 gap-4">',
  ],
  ["<Accordion multiple>", "<Show when={rawOpen()}><Accordion multiple>"],
  ["</Accordion>", "</Accordion></Show>"],
]
const contextCollapse = (): Plugin => ({
  name: "opencode-tauri:context-collapse",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(CONTEXT_FILE)) return null
    let out = code
    for (const [from, to] of CONTEXT_PATCHES) {
      if (out.split(from).length !== 2) throw new Error(`contextCollapse: expected one match in ${CONTEXT_FILE} for: ${from.slice(0, 60)}...`)
      out = out.replace(from, () => to)
    }
    const state = `const [rawOpen, setRawOpen] = createSignal(globalThis.localStorage?.getItem("rustycode.rawMessages") === "1")
const toggleRaw = () => {
  const next = !rawOpen()
  setRawOpen(next)
  try { globalThis.localStorage?.setItem("rustycode.rawMessages", next ? "1" : "0") } catch {}
}
`
    const usage = JSON.stringify(path.join(here, "src/usage/index.ts"))
    return { code: `import { renderUsage } from ${usage}\n` + state + out, map: null }
  },
})

// 9. Token saving lines in the Context tab (src/tokens/): the last reply's cache hit rate and what a model switch would
// re-read without cache, placed above the "Raw messages" block. The anchor ends before the raw messages title that
// contextCollapse() rewrites, so the two patches never overlap whichever runs first. It must match exactly once.
const TOKENS_ANCHOR = '        <div class="flex flex-col gap-2">\n          <div class="flex items-center justify-between">'
const tokenSaving = (): Plugin => ({
  name: "opencode-tauri:token-saving",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(CONTEXT_FILE)) return null
    if (code.split(TOKENS_ANCHOR).length !== 2) throw new Error(`tokenSaving: expected one match in ${CONTEXT_FILE} for: ${TOKENS_ANCHOR.slice(0, 60)}...`)
    const out = code.replace(TOKENS_ANCHOR, () => `        {renderTokenSaving(ctx, props.session, context, messages, info)}\n${TOKENS_ANCHOR}`)
    const mod = JSON.stringify(path.join(here, "src/tokens/index.ts"))
    return { code: `import { renderTokenSaving } from ${mod}\n${out}`, map: null }
  },
})

// 10. Task routing control panel in the Context tab (src/routing/): 3-way mode toggle (Auto | Inherit | Explicit),
// default model/variant picker, and static rule editor synced live with the delegation plugin via RPC.
// Anchors on the stats grid closing tag so it never overlaps contextCollapse() or tokenSaving(). Must match once.
const ROUTING_ANCHOR = `          <For each={stats}>
            {(stat) => <Show when={stat.value()}>{(value) => <Stat label={ctx.t(stat.label)} value={value()} />}</Show>}
          </For>
        </div>`
const taskRouting = (): Plugin => ({
  name: "opencode-tauri:task-routing",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(CONTEXT_FILE)) return null
    if (code.split(ROUTING_ANCHOR).length !== 2) throw new Error(`taskRouting: expected one match in ${CONTEXT_FILE}`)
    const out = code.replace(ROUTING_ANCHOR, () => `${ROUTING_ANCHOR}\n        {renderTaskRouting(props.session)}`)
    const mod = JSON.stringify(path.join(here, "src/routing/index.ts"))
    return { code: `import { renderTaskRouting } from ${mod}\n${out}`, map: null }
  },
})

// 6. The right panel's open/closed state is stored per tab, and the Inbox sidebar opens sessions without making one, so
// the header buttons (context ring, session details, toggle review) did nothing on those sessions. The shared side panel
// setting skips the per-tab store, so it now defaults to on (a value the member has set themselves still wins).
const SETTINGS_FILE = "/packages/app/src/settings/model.tsx"
const SHARED_FROM = "sharedSidePanel: withFallback(() => store.general?.sharedSidePanel, false),"
const sharedSidePanel = (): Plugin => ({
  name: "opencode-tauri:shared-side-panel",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(SETTINGS_FILE)) return null
    if (code.split(SHARED_FROM).length !== 2) throw new Error(`sharedSidePanel: expected one match in ${SETTINGS_FILE}`)
    return { code: code.replace(SHARED_FROM, () => SHARED_FROM.replace("false)", "true)")), map: null }
  },
})

// 5. The sidebar's Working section sits just above Recent (under New session), not on a shelf at the bottom corner.
// OpenCode already has a shelf/inline setting, but "inline" puts Working below Recent, so the placement is forced here
// and the section is moved ahead of Recent, in the list and in the keyboard order. Anchors must match exactly once.
const WORKING_FILE = "/packages/app/src/shell/titlebar/inbox.tsx"
const WORKING_PATCHES: [string, string][] = [
  ['const shelf = () => state.workingPlacement === "shelf"', "const shelf = () => false"],
  [
    "      ...visible.recent,\n      ...(shelf() ? [] : working),",
    "      ...(shelf() ? [] : working),\n      ...visible.recent,",
  ],
  [
    "sections={groups}",
    'sections={(() => { const w = groups.find((g) => g.id === "working"); const rest = groups.filter((g) => g.id !== "working"); const i = rest.findIndex((g) => g.id === "recent"); return !w || i < 0 ? groups : [...rest.slice(0, i), w, ...rest.slice(i)] })()}',
  ],
  // Sub-agents (child sessions) that are busy get an indented row under their parent while it is Working; the rows
  // live in src/subagents/. The card is wrapped in a fragment so the rows can follow it.
  [
    "{(entry) => (\n            <InboxSessionCard\n              ref={(element) => {",
    "{(entry) => (\n            <>\n            <InboxSessionCard\n              ref={(element) => {",
  ],
  [
    "<DeleteDialog title={current.session.title} onConfirm={() => void inbox.remove(current)} />\n                ))\n              }}\n            />\n          )}",
    "<DeleteDialog title={current.session.title} onConfirm={() => void inbox.remove(current)} />\n                ))\n              }}\n            />\n            {renderSubAgents(entry, (session) => inbox.open({ ...entry(), session }))}\n            </>\n          )}",
  ],
]
const sidebarWorking = (): Plugin => ({
  name: "opencode-tauri:sidebar-working",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(WORKING_FILE)) return null
    let out = code
    for (const [from, to] of WORKING_PATCHES) {
      if (out.split(from).length !== 2) throw new Error(`sidebarWorking: expected one match in ${WORKING_FILE} for: ${from.slice(0, 60)}...`)
      out = out.replace(from, () => to)
    }
    const mod = JSON.stringify(path.join(here, "src/subagents/index.ts"))
    const status = JSON.stringify(path.join(here, "src/status/index.ts"))
    return { code: `import { renderSubAgents } from ${mod}\nimport ${status}\n${out}`, map: null }
  },
})

// 7. Submitting the first message of a new session opens the Context pane at once, so the usage meters are in view while
// the model works. prepareSession (draft becomes session) only runs for that first message, so follow-ups and a pane the
// member closed are left alone. The session id is handed over on globalThis; the Context ring (already mounted in the
// session header) opens the pane when it sees its session id there. Each anchor must match exactly once.
const AUTO_CONTEXT_FILES: Record<string, [string, string][]> = {
  "/packages/app/src/shell/tabs/tabs.tsx": [
    [
      'const next = { type: "session" as const, ...session }',
      'const next = { type: "session" as const, ...session }\n        ;((globalThis as any).__rustycodeAutoContext ??= new Set<string>()).add(session.sessionId)',
    ],
  ],
  "/packages/gui-plugins/src/context/indicator.tsx": [
    [
      'import { Show, createMemo, type ComponentProps, type JSX } from "solid-js"',
      'import { Show, createEffect, createMemo, type ComponentProps, type JSX } from "solid-js"',
    ],
    [
      "  const circle = () => (",
      `  createEffect(() => {
    const id = props.session.id
    const pending = (globalThis as any).__rustycodeAutoContext as Set<string> | undefined
    if (!id || !pending?.has(id)) return
    pending.delete(id)
    viewContext()
  })

  const circle = () => (`,
    ],
  ],
  // The Context pane is never wider than 28% of the window, on any session, however it was opened (D32). The panel
  // declares the share; the screen layout caps its width with it, above any width saved for a session or by a drag.
  "/packages/gui-plugins/src/context/renderer.tsx": [
    ['      region: "side",\n', '      region: "side",\n      ...{ maxShare: 0.28 },\n'],
  ],
  "/packages/app/src/session/screen-layout.ts": [
    [
      'import { createMemo, type Accessor } from "solid-js"',
      'import { createMemo, createSignal, onCleanup, type Accessor } from "solid-js"',
    ],
    [
      "  const sized = createMemo(() => {",
      `  const [windowWidth, setWindowWidth] = createSignal(window.innerWidth)
  const onWindowResize = () => setWindowWidth(window.innerWidth)
  window.addEventListener("resize", onWindowResize)
  onCleanup(() => window.removeEventListener("resize", onWindowResize))

  const sized = createMemo(() => {`,
    ],
    [
      "    const key = panelKey(entry.plugin, entry.provider.id)\n",
      `    const key = panelKey(entry.plugin, entry.provider.id)
    const share = (entry.provider as { maxShare?: number }).maxShare

    if (share) {
      const max = Math.max(SIDE_PANE_WIDTH_MIN, Math.round(windowWidth() * share))

      return {
        width: Math.min(input.widths.get(key) ?? max, max),
        resize: (next: number) => input.widths.set(key, next),
      }
    }
`,
    ],
  ],
}
const autoContext = (): Plugin => ({
  name: "opencode-tauri:auto-context",
  enforce: "pre",
  transform(code, id) {
    const clean = id.split("?")[0]
    const file = Object.keys(AUTO_CONTEXT_FILES).find((f) => clean.endsWith(f))
    if (!file) return null
    let out = code
    for (const [from, to] of AUTO_CONTEXT_FILES[file]) {
      if (out.split(from).length !== 2) throw new Error(`autoContext: expected one match in ${file} for: ${from.slice(0, 60)}...`)
      out = out.replace(from, () => to)
    }
    return { code: out, map: null }
  },
})

// 8. The desktop buddy's feed (src/buddy/): a component that renders nothing, mounted in MainShell because MainShell stays
// mounted across routes and sits inside every provider the session inbox needs (the Inbox sidebar is only mounted in
// the Inbox layout). It sends the buddy each root session's state and opens the session a buddy click asks for. The anchor
// must match exactly once.
const BUDDY_FILE = "/packages/app/src/shell/shell.tsx"
const BUDDY_ANCHOR = "      <Titlebar verticalTabs={verticalTabs() ? { mount: state.tabsMount } : undefined} />"
const buddyFeed = (): Plugin => ({
  name: "opencode-tauri:buddy-feed",
  enforce: "pre",
  transform(code, id) {
    if (!id.split("?")[0].endsWith(BUDDY_FILE)) return null
    if (code.split(BUDDY_ANCHOR).length !== 2) throw new Error(`buddyFeed: expected one match in ${BUDDY_FILE} for: ${BUDDY_ANCHOR.slice(0, 60)}...`)
    const out = code.replace(BUDDY_ANCHOR, () => `      <BuddyFeed />\n${BUDDY_ANCHOR}`)
    const mod = JSON.stringify(path.join(here, "src/buddy/index.ts"))
    return { code: `import { BuddyFeed } from ${mod}\n${out}`, map: null }
  },
})

// The self-test page and source maps are for scripts/selftest.sh only (RUSTYCODE_SELFTEST=1); a release app ships neither.
const selftest = process.env.RUSTYCODE_SELFTEST === "1"

export default defineConfig({
  root: path.resolve(here, "../desktop/src/renderer"),
  publicDir: path.resolve(here, "../app/public"),
  envDir: path.resolve(here, "env"),
  // multiselect() comes first: it patches the sidebar's source, which has to happen before the app plugin compiles it.
  plugins: [multiselect(), sidebarWorking(), contextCollapse(), tokenSaving(), taskRouting(), sharedSidePanel(), autoContext(), buddyFeed(), appPlugin, redirectIpcClient(), redirectBrand(), rebrand(), initialChunk],
  define: {
    "import.meta.env.OPENCODE_VERSION": JSON.stringify(version),
    "import.meta.env.VITE_OPENCODE_CHANNEL": JSON.stringify("dev"),
    "import.meta.env.OPENCODE_TEST_ONBOARDING": JSON.stringify(false),
  },
  server: { port: 1420, strictPort: true },
  build: {
    outDir: path.join(workspaceRoot, "dist/renderer"),
    emptyOutDir: true,
    sourcemap: selftest,
    target: "safari17",
    rolldownOptions: {
      input: {
        main: path.resolve(here, "../desktop/src/renderer/index.html"),
        ...(selftest ? { selftest: path.join(here, "src/selftest.ts") } : {}),
      },
      output: {
        // The self-test loads from a fixed path (/selftest.js); every other entry keeps its hashed name.
        entryFileNames: (chunk: { name: string }) => (chunk.name === "selftest" ? "selftest.js" : "assets/[name]-[hash].js"),
        codeSplitting: {
          groups: [{ name: (id: string) => (initialGraph.has(id) ? "app" : null), priority: 10 }],
        },
      },
    },
  },
})
