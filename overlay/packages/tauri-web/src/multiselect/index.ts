// Select several sidebar sessions and archive them together (a RustyCode addition; OpenCode's own app has no such thing).
// vite.config.ts patches the sidebar's session cards at build time to call these four functions; everything else lives here.
import { createEffect, createRoot, createSignal, onCleanup } from "solid-js"
import { archiveTargets, empty, inOrder, prune, range, toggle, type Selection } from "./selection"

const [selection, setSelection] = createSignal<Selection>(empty)
// Each visible row registers what its own Archive menu item does; bulk archive calls those same functions.
const archivers = new Map<string, () => void>()

const rows = () => Array.from(document.querySelectorAll<HTMLElement>("[data-session-key]"))
const order = () => rows().map((el) => el.dataset.sessionKey!)

/** For the row's `data-multi-selected` attribute. */
export const multiSelected = (key: string) => selection().keys.includes(key)

/** Called inside each row: tells the list what this row's Archive does, and forgets it when the row goes. */
export function multiRegister(key: () => string, archive: () => () => void) {
  createEffect(() => {
    const k = key()
    const fn = archive()
    archivers.set(k, fn)
    onCleanup(() => {
      if (archivers.get(k) === fn) archivers.delete(k)
      // A row that is only being re-drawn comes straight back; one that is really gone leaves the selection.
      queueMicrotask(() => setSelection((s) => prune(s, new Set(archivers.keys()))))
    })
  })
}

/**
 * A press on a sidebar card, caught in the capture phase on the document before the card sees it. The card opens its
 * session on click, so the click is what Cmd and Shift take over: they select and the card does not open. A plain
 * click clears any selection and opens the session as usual. Right click is left alone (the card menu), and so is Ctrl
 * click, which is the Mac's right click.
 */
const rowKey = (e: MouseEvent) => (e.target as Element | null)?.closest?.<HTMLElement>("[data-session-key]")?.dataset.sessionKey

function click(e: MouseEvent) {
  if (e.button !== 0) return
  const key = rowKey(e)
  if (!key) return
  if (e.metaKey) {
    e.preventDefault()
    e.stopPropagation()
    setSelection((s) => toggle(s, key))
  } else if (e.shiftKey) {
    e.preventDefault()
    e.stopPropagation()
    setSelection((s) => range(s, key, order()))
  } else if (selection().keys.length > 0) {
    setSelection(empty)
  }
}

/** Shift click must not also select text. */
function down(e: MouseEvent) {
  if (e.button === 0 && e.shiftKey && rowKey(e)) e.preventDefault()
}

/** The row menu's Archive: the whole selection from inside a larger one, else just this row. */
export function multiArchive(key: string, single: () => void) {
  const keys = archiveTargets(selection(), key, order())
  if (keys.length === 1 && keys[0] === key) return single()
  archiveAll(keys)
}

function archiveAll(keys: string[]) {
  setSelection(empty)
  // Each runs the row's own archive, so a failure shows OpenCode's usual error for that one session and the rest carry on.
  for (const k of keys) archivers.get(k)?.()
}

// The bar at the bottom of the sidebar: how many are selected, Archive, Clear.
function bar() {
  const el = document.createElement("div")
  el.setAttribute("data-multi-bar", "")
  el.setAttribute("role", "toolbar")
  el.setAttribute("aria-label", "Selected sessions")
  const label = document.createElement("span")
  const archive = document.createElement("button")
  const clear = document.createElement("button")
  archive.type = clear.type = "button"
  clear.textContent = "Clear"
  archive.onclick = () => archiveAll(inOrder(selection(), order()))
  clear.onclick = () => setSelection(empty)
  el.append(label, archive, clear)
  document.body.append(el)
  return { el, label, archive }
}

const css = `
[data-session-key][data-multi-selected]{background:rgba(217,86,31,.24) !important;box-shadow:inset 3px 0 0 #d9561f}
[data-multi-bar]{position:fixed;bottom:16px;z-index:2147483000;display:flex;align-items:center;gap:8px;padding:6px 8px 6px 12px;border-radius:12px;
 background:var(--surface-raised-stronger-non-alpha,var(--surface-raised-base,#2a2a2a));color:var(--text-strong,inherit);
 box-shadow:0 0 0 1px var(--border-weak-base,rgba(255,255,255,.12)),0 8px 24px rgba(0,0,0,.35);font-size:13px;white-space:nowrap}
[data-multi-bar] button{font:inherit;color:inherit;border:0;border-radius:8px;padding:4px 10px;cursor:pointer;background:var(--surface-base-hover,rgba(255,255,255,.08))}
[data-multi-bar] button:first-of-type{background:#d9561f;color:#fff;font-weight:600}
[data-multi-bar] button:hover{filter:brightness(1.2)}
`

createRoot(() => {
  const style = document.createElement("style")
  style.textContent = css
  document.head.append(style)

  let ui: ReturnType<typeof bar> | undefined
  createEffect(() => {
    const count = selection().keys.length
    if (count === 0) return void ui?.el.remove()
    ui ??= bar()
    if (!ui.el.isConnected) document.body.append(ui.el)
    ui.label.textContent = `${count} selected`
    ui.archive.textContent = count === 1 ? "Archive" : `Archive ${count}`
    // Sit under the sidebar: line up with the left edge of the selected rows.
    const first = document.querySelector<HTMLElement>("[data-session-key][data-multi-selected]")
    ui.el.style.left = `${Math.max(8, first?.getBoundingClientRect().left ?? 16)}px`
  })

  document.addEventListener("click", click, true)
  document.addEventListener("mousedown", down, true)

  // Escape clears the selection without being consumed, so it still does whatever it did before.
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && selection().keys.length > 0) setSelection(empty)
  })
})
