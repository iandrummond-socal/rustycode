// "Token saving" block at the top of the Context pane's figures (a RustyCode addition): the last reply's cache hit
// rate, roughly how many tokens a switch to another model would re-read without cache, and under them the "Hand off"
// button (./handoff.tsx). The sums live in ./cache; the tokenSaving() patch in vite.config.ts calls renderTokenSaving()
// from the Context tab. The figure lines hide while there are no figures; the button decides its own visibility.
import { createEffect, type Accessor } from "solid-js"
import { createComponent, insert } from "solid-js/web"
import type { Context, MountedSession } from "@opencode/plugin/gui"
import type { SessionInfo, SessionMessageInfo } from "@opencode/client/promise"
import { cacheHitLabel, rereadLabel, type CacheTokens } from "./cache"
import { HandoffButton } from "./handoff"

type ContextFigures = { tokens: CacheTokens; total: number }

const css = `
[data-token-saving]{display:flex;flex-direction:column;gap:8px}
[data-token-saving-figures]{display:flex;flex-direction:column;gap:4px;font-size:12px;color:var(--text-weak,#999)}
[data-token-saving-figures][hidden]{display:none}
[data-token-saving-handoff]:empty{display:none}
`
let styled = false
const ensureStyle = () => {
  if (styled) return
  styled = true
  const style = document.createElement("style")
  style.textContent = css
  document.head.append(style)
}

export function renderTokenSaving(
  ctx: Context,
  session: MountedSession,
  context: Accessor<ContextFigures | undefined>,
  messages: Accessor<ReadonlyArray<SessionMessageInfo>>,
  info: Accessor<SessionInfo | undefined>,
): HTMLElement {
  ensureStyle()
  const root = document.createElement("div")
  root.setAttribute("data-token-saving", "")

  const figures = document.createElement("div")
  figures.setAttribute("data-token-saving-figures", "")
  figures.hidden = true

  const button = document.createElement("div")
  button.setAttribute("data-token-saving-handoff", "")
  insert(button, createComponent(HandoffButton, { ctx, session, messages, info }))

  root.append(figures, button)

  createEffect(() => {
    const c = context()
    if (!c) {
      figures.hidden = true
      figures.replaceChildren()
      return
    }
    const hit = document.createElement("div")
    hit.textContent = cacheHitLabel(c.tokens)
    const reread = document.createElement("div")
    reread.textContent = rereadLabel(c.total)
    figures.replaceChildren(hit, reread)
    figures.hidden = false
  })

  return root
}
