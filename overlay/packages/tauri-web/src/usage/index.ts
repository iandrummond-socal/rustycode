// "Subscription usage" block at the top of the Context pane (a RustyCode addition): how much of the OpenAI (Codex) and
// OpenCode Go limits are used, as bars with their reset times. The numbers come from two read-only Tauri commands in
// src-tauri/src/usage.rs; a source that can't be read shows "Unavailable" and never a stale bar.
// vite.config.ts patches the Context tab to call renderUsage(); everything else lives here.
import { invoke } from "@tauri-apps/api/core"
import { onCleanup } from "solid-js"

type Win = { id: string; label: string; percent: number; resetsAt: number | string | null }
type Result = { plan?: string | null; windows?: Win[]; error?: string }
type Source = { key: string; title: string; command: string }

const SOURCES: Source[] = [
  { key: "openai", title: "OpenAI", command: "usage_openai" },
  { key: "go", title: "OpenCode Go", command: "usage_go" },
]
const REFRESH_MS = 3 * 60_000
const FOLD_KEY = "rustycode.usage"

const css = `
[data-usage]{display:flex;flex-direction:column;gap:8px}
[data-usage] .u-head{display:flex;align-items:center;justify-content:space-between;background:none;border:0;padding:0;cursor:pointer;color:var(--text-weak,#999);font-size:12px;width:100%}
[data-usage] .u-head:hover{color:var(--text-base,inherit)}
[data-usage] .u-head svg{transition:transform .12s}
[data-usage] .u-card{border:1px solid var(--border-weak-base,rgba(128,128,128,.25));border-radius:10px;padding:10px 12px;display:flex;flex-direction:column;gap:9px}
[data-usage] .u-top{display:flex;justify-content:space-between;font-size:12px;color:var(--text-strong,inherit)}
[data-usage] .u-top span:last-child{color:var(--text-weak,#999)}
[data-usage] .u-line{display:flex;justify-content:space-between;font-size:12px;color:var(--text-weak,#999);margin-bottom:3px}
[data-usage] .u-line b{font-weight:400;color:var(--text-strong,inherit)}
[data-usage] .u-track{height:5px;border-radius:3px;background:var(--border-weak-base,rgba(128,128,128,.25));overflow:hidden}
[data-usage] .u-fill{height:100%;border-radius:3px;background:#6ea1e8}
[data-usage] .u-fill[data-hot]{background:#ff5a1f}
[data-usage] .u-off{font-size:12px;color:var(--text-weak,#999)}
`
let styled = false
const ensureStyle = () => {
  if (styled) return
  styled = true
  const style = document.createElement("style")
  style.textContent = css
  document.head.append(style)
}

const state = new Map<string, Result>()
let lastFetch = 0
let inflight: Promise<void> | undefined

const refresh = (force = false) => {
  if (inflight) return inflight
  if (!force && Date.now() - lastFetch < REFRESH_MS / 2) return Promise.resolve()
  inflight = Promise.all(
    SOURCES.map(async (s) => {
      try {
        state.set(s.key, (await invoke<Result>(s.command)) ?? { error: "No answer" })
      } catch (e) {
        state.set(s.key, { error: "Unavailable" })
      }
    }),
  ).then(() => {
    lastFetch = Date.now()
    inflight = undefined
  })
  return inflight
}

const resetText = (at: number | string | null) => {
  if (at === null || at === undefined) return ""
  const ms = typeof at === "number" ? at * 1000 : Date.parse(at)
  if (!Number.isFinite(ms)) return ""
  const date = new Date(ms)
  const days = (ms - Date.now()) / 86_400_000
  const time = date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })
  if (days < 1 && date.getDate() === new Date().getDate()) return `resets ${time}`
  if (days < 7) return `resets ${date.toLocaleDateString([], { weekday: "short" })} ${time}`
  return `resets ${date.toLocaleDateString([], { day: "numeric", month: "short" })}`
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string) => {
  const node = document.createElement(tag)
  if (cls) node.className = cls
  if (text !== undefined) node.textContent = text
  return node
}

const card = (source: Source, result: Result | undefined) => {
  const box = el("div", "u-card")
  const top = el("div", "u-top")
  top.append(el("span", undefined, source.title), el("span", undefined, result?.plan ? `${result.plan[0].toUpperCase()}${result.plan.slice(1)} plan` : ""))
  box.append(top)
  if (!result) return box.appendChild(el("div", "u-off", "Loading…")), box
  if (result.error || !result.windows?.length) return box.appendChild(el("div", "u-off", `Unavailable${result.error ? `: ${result.error}` : ""}`)), box
  for (const w of result.windows) {
    const line = el("div", "u-line")
    const when = resetText(w.resetsAt)
    line.append(el("span", undefined, when ? `${w.label} · ${when}` : w.label), el("b", undefined, `${w.percent}%`))
    const track = el("div", "u-track")
    const fill = el("div", "u-fill")
    fill.style.width = `${w.percent}%`
    if (w.percent >= 90) fill.setAttribute("data-hot", "")
    track.append(fill)
    const row = el("div")
    row.append(line, track)
    box.append(row)
  }
  return box
}

export function renderUsage(): HTMLElement {
  ensureStyle()
  const root = el("div")
  root.setAttribute("data-usage", "")
  let open = globalThis.localStorage?.getItem(FOLD_KEY) !== "0"

  const draw = () => {
    const head = el("button", "u-head")
    head.type = "button"
    head.setAttribute("aria-expanded", String(open))
    const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg")
    chevron.setAttribute("viewBox", "0 0 20 20")
    chevron.setAttribute("width", "14")
    chevron.setAttribute("height", "14")
    chevron.setAttribute("fill", "none")
    chevron.setAttribute("stroke", "currentColor")
    chevron.setAttribute("stroke-width", "1.6")
    chevron.style.transform = open ? "rotate(90deg)" : "none"
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path")
    path.setAttribute("d", "M7 4l6 6-6 6")
    chevron.append(path)
    const label = el("span", undefined, "Subscription usage")
    const right = el("span")
    right.style.cssText = "display:flex;align-items:center;gap:8px"
    const stamp = lastFetch ? `Updated ${new Date(lastFetch).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}` : ""
    right.append(el("span", undefined, stamp), chevron)
    head.append(label, right)
    head.onclick = () => {
      open = !open
      try { globalThis.localStorage?.setItem(FOLD_KEY, open ? "1" : "0") } catch {}
      draw()
    }
    root.replaceChildren(head, ...(open ? SOURCES.map((s) => card(s, state.get(s.key))) : []))
  }

  draw()
  const tick = (force = false) => void refresh(force).then(draw)
  tick()
  const timer = setInterval(() => tick(true), REFRESH_MS)
  onCleanup(() => clearInterval(timer))
  return root
}
