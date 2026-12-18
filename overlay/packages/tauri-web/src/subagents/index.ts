// Sub-agents under their session in the sidebar (a RustyCode addition; OpenCode's own sidebar lists only top-level sessions).
// vite.config.ts patches the sidebar's session rows to call renderSubAgents after each row; everything else lives here.
// A sub-agent is a child session. While its parent is Working, each child that is itself busy gets a small indented row
// that opens it. Nothing is stored: the rows follow the live session data.
import { createEffect, createMemo, onCleanup } from "solid-js"
import { formatSubagentModelPill, formatSubagentTooltip, type Session } from "./format"

export { formatSubagentModelPill, formatSubagentTooltip, type Session, type SubagentModelRef, type SubagentSessionMeta } from "./format"

type Entry = {
  status: string
  session: Session
  ctx: {
    data: {
      session: {
        family: (id: string) => string[]
        get: (id: string) => Session | undefined
        status: (id: string) => string | undefined
        pending: { list: (id: string) => { type: string }[] }
      }
    }
  }
}

const busy = (data: Entry["ctx"]["data"], id: string) =>
  data.session.status(id) === "running" || data.session.pending.list(id).some((item) => item.type !== "synthetic")

const css = `
[data-subagents]{display:flex;flex-direction:column}
[data-subagent]{display:flex;align-items:center;gap:6px;margin:0 8px 0 30px;padding:3px 8px;border-radius:6px;font-size:12px;line-height:16px;
 color:var(--text-weak,#999);cursor:pointer;white-space:nowrap;overflow:hidden}
[data-subagent]:hover{background:var(--surface-base-hover,rgba(255,255,255,.08));color:var(--text-base,inherit)}
[data-subagent] i{flex:none;width:6px;height:6px;border-radius:50%;background:#3b82f6;animation:rc-sub-pulse 1.2s ease-in-out infinite}
[data-subagent] [data-subagent-title]{overflow:hidden;text-overflow:ellipsis;min-width:0;flex:1 1 auto}
[data-subagent] [data-subagent-model]{flex:none;max-width:110px;overflow:hidden;text-overflow:ellipsis;padding:0 5px;border-radius:4px;font-size:10px;line-height:15px;
 background:var(--surface-raised-base,rgba(255,255,255,.07));color:var(--text-weak,#999)}
@keyframes rc-sub-pulse{50%{opacity:.3}}
`
let styled = false
const ensureStyle = () => {
  if (styled) return
  styled = true
  const style = document.createElement("style")
  style.textContent = css
  document.head.append(style)
}

/** The sub-agent rows for one sidebar row. `entry` is an accessor so the rows follow the live data. */
export function renderSubAgents(entry: () => Entry, open: (session: Session) => void): HTMLElement {
  ensureStyle()
  const box = document.createElement("div")
  box.setAttribute("data-subagents", "")

  const kids = createMemo(() => {
    const current = entry()
    if (current.status !== "working") return []
    const data = current.ctx.data
    return data.session
      .family(current.session.id)
      .filter((id) => id !== current.session.id && busy(data, id))
      .flatMap((id) => {
        const session = data.session.get(id)
        return session ? [session] : []
      })
  })

  createEffect(() => {
    box.replaceChildren(
      ...kids().map((session) => {
        const row = document.createElement("div")
        row.setAttribute("data-subagent", "")
        row.setAttribute("role", "button")
        row.title = formatSubagentTooltip(session)
        const dot = document.createElement("i")
        const label = document.createElement("span")
        label.setAttribute("data-subagent-title", "")
        label.textContent = session.title?.trim() || "Sub-agent"
        row.append(dot, label)
        const pillText = formatSubagentModelPill(session.model)
        if (pillText) {
          const pill = document.createElement("span")
          pill.setAttribute("data-subagent-model", "")
          pill.textContent = pillText
          row.append(pill)
        }
        row.onclick = () => open(session)
        return row
      }),
    )
  })
  onCleanup(() => box.replaceChildren())

  return box
}
