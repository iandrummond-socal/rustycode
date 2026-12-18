// The desktop buddy's feed (a RustyCode addition): a component that renders nothing and tells Rust, through the
// buddy_snapshot command, what every root session is doing. It reads the same session inbox the Inbox sidebar reads, so
// auto-approve rules, read state and sub-agent roll-up stay upstream's. Rust only ever sees random tokens and states:
// no title, id, path or server address leaves the page. A buddy click comes back as `buddy-open` and opens that session the
// way OpenCode's own notifications do. Nothing here answers, approves or dismisses anything.
// vite.config.ts mounts <BuddyFeed /> in MainShell; every rule it applies lives in rules.ts.
import { invoke } from "@tauri-apps/api/core"
import { emit, type UnlistenFn } from "@tauri-apps/api/event"
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow"
import { createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js"
import { createSessionInbox, inboxArchived, type InboxEntry } from "@/shell/titlebar/inbox-model"
import { openNotificationSession } from "@/shell/notifications/notification"
import { useGlobal, type ServerCtx } from "@/runtime/server/runtime"
import { ServerConnection, useServers } from "@/runtime/server/registry"
import { useTabs } from "@/shell/tabs/tabs"
import {
  Finishes,
  Held,
  ServerGate,
  Tokens,
  applyExecution,
  buildSessions,
  createSender,
  feedReady,
  parseMode,
  randomId,
  type ExecutionKind,
  type FeedEntry,
  type BuddyMode,
} from "./rules"

// Registers a listener on this window only (Rust sends with emit_to("main")). A listener that finishes registering
// after its owner is gone is removed at once.
function listenHere<T>(name: string, handler: (payload: T) => void): Promise<boolean> {
  let gone = false
  let stop: UnlistenFn | undefined
  onCleanup(() => {
    gone = true
    stop?.()
  })
  return getCurrentWebviewWindow()
    .listen<T>(name, (event) => {
      if (!gone) handler(event.payload)
    })
    .then(
      (unlisten) => {
        if (gone) unlisten()
        else stop = unlisten
        return !gone
      },
      () => false,
    )
}

// The window counts as focused only while it has focus and is shown; a hidden main window never acknowledges a finish.
function createFocus() {
  const read = () => document.hasFocus() && !document.hidden
  const [focused, setFocused] = createSignal(read())
  const sync = () => setFocused(read())
  window.addEventListener("focus", sync)
  window.addEventListener("blur", sync)
  document.addEventListener("visibilitychange", sync)
  onCleanup(() => {
    window.removeEventListener("focus", sync)
    window.removeEventListener("blur", sync)
    document.removeEventListener("visibilitychange", sync)
  })
  return focused
}

function startFeed() {
  const global = useGlobal()
  const servers = useServers()
  const tabs = useTabs()
  // Without the archived list: the buddy speaks for what is live, as Home does.
  const inbox = createSessionInbox()
  const focused = createFocus()

  const feed = randomId()
  const finishes = new Finishes()
  const held = new Held()
  const tokens = new Tokens(randomId)
  const gate = new ServerGate()
  // Bumped whenever the plain-object state above changes, so the send effect runs again.
  const [version, setVersion] = createSignal(0)
  const bump = () => setVersion((value) => value + 1)

  // From the server list, not from the inbox rows: a server with no rows yet would otherwise miss its first job.
  const connections = createMemo(() =>
    servers.visible.flatMap((conn) => {
      const server = ServerConnection.key(conn)
      const ctx = global.serverCtx(server)
      return ctx ? [{ server, ctx }] : []
    }),
  )

  const execution = (server: string, ctx: ServerCtx, sessionID: string, kind: ExecutionKind) => {
    const info = ctx.data.session.get(sessionID)
    if (!info) {
      // Whether it is a root decides whether the ending counts, so wait for its details and load them if nothing is.
      held.push(server, sessionID, kind)
      void ctx.data.session.sync(sessionID).catch(() => undefined)
      bump()
      return
    }
    if (applyExecution(finishes, `${server}\0${sessionID}`, server, kind, info.parentID)) bump()
  }

  createEffect(() => {
    connections().forEach(({ server, ctx }) => {
      const on = ctx.data.on
      onCleanup(on("session.execution.started", (event) => execution(server, ctx, event.data.sessionID, "started")))
      onCleanup(on("session.execution.succeeded", (event) => execution(server, ctx, event.data.sessionID, "succeeded")))
      onCleanup(on("session.execution.failed", (event) => execution(server, ctx, event.data.sessionID, "failed")))
      onCleanup(
        on("session.execution.interrupted", (event) => {
          // The service stopping is not the person stopping a job.
          if (event.data.reason === "shutdown") return
          execution(server, ctx, event.data.sessionID, "interrupted")
        }),
      )
      const drop = (sessionID: string) => finishes.clear(`${server}\0${sessionID}`) && bump()
      onCleanup(on("session.archived", (event) => drop(event.data.sessionID)))
      onCleanup(on("session.deleted", (event) => drop(event.data.sessionID)))
      // The data store re-reads the running sessions on every (re)connect (data.ts, case "server.connected") but says
      // nothing when that read lands. The same read here vouches for the server once it is answered.
      onCleanup(
        on("server.connected", () => {
          const read = gate.connectedEvent(server)
          bump()
          void Promise.resolve()
            .then(() => ctx.sdk.api.session.active())
            .catch(() => undefined)
            .then(() => gate.readSettled(server, read) && bump())
        }),
      )
    })
  })

  // Connection status, per server. A drop forgets that server's finishes: an ending missed while away cannot be told
  // from one seen, so none hops later.
  createEffect(() => {
    connections().forEach(({ server, ctx }) => {
      const status = ctx.sdk.connection.status()
      untrack(() => {
        if (gate.status(server, status)) {
          finishes.forgetServer(server)
          held.forgetServer(server)
        }
        bump()
      })
    })
  })

  // Held events resolve once the session's details load: a root's ending counts, a sub-agent's never does.
  createEffect(() => {
    version()
    const byServer = new Map<string, ServerCtx>(connections().map((item) => [item.server, item.ctx]))
    let changed = false
    untrack(() => held.pending()).forEach(({ server, sessionID }) => {
      const ctx = byServer.get(server)
      if (!ctx) return
      const info = ctx.data.session.get(sessionID)
      if (!info && !ctx.data.session.missing(sessionID)) return
      untrack(() =>
        held.take(server, sessionID).forEach((kind) => {
          if (info) changed = applyExecution(finishes, `${server}\0${sessionID}`, server, kind, info.parentID) || changed
        }),
      )
    })
    if (changed) untrack(bump)
  })

  // As the sidebar does (inbox.tsx, "load every working one"): the client refreshes `time.idle` only for loaded
  // sessions when a run ends, so load each working one.
  createEffect(() => {
    inbox.entries().forEach((entry) => {
      if (entry.status !== "working" || entry.ctx.data.session.get(entry.session.id)) return
      void entry.ctx.data.session.sync(entry.session.id).catch(() => undefined)
    })
  })

  // The latest plain view of the rows; the sender builds each snapshot from it when it sends.
  let view: { ready: boolean; entries: FeedEntry[] } = { ready: false, entries: [] }

  const sender = createSender({
    feed,
    now: () => Date.now(),
    wait: (ms, fn) => {
      const timer = setTimeout(fn, ms)
      return () => clearTimeout(timer)
    },
    build: () => buildSessions(view.entries, view.ready, finishes, tokens),
    send: (snapshot) => invoke("buddy_snapshot", { snapshot }),
    failed: () => console.warn("[buddy] could not send the buddy's state"),
  })
  onCleanup(() => sender.dispose())

  createEffect(() => {
    version()
    const isFocused = focused()
    const rows = inbox.entries().filter((entry) => gate.included(entry.server))
    const included = connections().filter((item) => gate.included(item.server)).length
    view = {
      ready: feedReady(inbox.loading(), included),
      entries: rows.map(
        (entry: InboxEntry): FeedEntry => ({
          key: entry.key,
          server: entry.server,
          status: entry.status,
          since: entry.since,
          archived: inboxArchived(entry),
          onScreen: isFocused && inbox.selected(entry),
        }),
      ),
    }
    untrack(() => sender.request())
  })

  // A click on the buddy. Another feed's token, or a row no longer listed, opens nothing here; Rust has already shown
  // the window. Opening goes through OpenCode's own notification path, which works in every sidebar layout. The
  // outcome goes back as one fixed word, never the token or the session: debug builds log it, release builds ignore it.
  const report = (outcome: "opened" | "other-feed" | "unknown-token") => void emit("buddy-open-result", { outcome }).catch(() => undefined)
  void listenHere<{ feed?: string; token?: string }>("buddy-open", (payload) => {
    if (payload?.feed !== feed || typeof payload.token !== "string") return report("other-feed")
    const key = tokens.key(payload.token)
    const entry = key === undefined ? undefined : untrack(() => inbox.byKey().get(key))
    if (!entry) return report("unknown-token")
    openNotificationSession(tabs, entry.server, entry.session.id)
    report("opened")
  })
}

/** Mounted once in MainShell. Runs the feed only while the buddy is on, so Off leaves no subscription behind. */
export function BuddyFeed() {
  const [mode, setMode] = createSignal<BuddyMode>("off")
  let heard = false

  // The listener goes first and the question second, so a change in between is not lost; a change heard before the
  // answer is newer than it. A build without the command (not macOS) stays off quietly.
  void listenHere<{ mode?: unknown }>("buddy-mode", (payload) => {
    heard = true
    setMode(parseMode(payload?.mode))
  }).then((live) => {
    if (!live) return
    invoke<string>("buddy_mode").then(
      (value) => {
        if (!heard) setMode(parseMode(value))
      },
      () => undefined,
    )
  })

  const on = createMemo(() => mode() !== "off")
  // Switching Compact and Buddy keeps the feed; Off disposes every effect and subscription inside it.
  createMemo(() => {
    if (on()) startFeed()
  })

  return null
}
