// The desktop buddy's feed rules (a RustyCode addition): plain data in, plain data out, no Solid and no app imports, so
// every rule is tested with `bun test`. index.ts wires these to the live session data and sends the result to Rust.
// The shapes here are the page-to-Rust contract in src-tauri/src/buddy/reduce.rs; fixtures/snapshot.json pins them.

export type UpstreamStatus = "approval" | "input" | "working" | "failed" | "done" | "ready"
export type BuddyState = "approval" | "input" | "working" | "idle"
export type Outcome = "succeeded" | "failed" | "interrupted"
export type BuddyFinish = { seq: number; outcome: Outcome }
export type BuddySession = { token: string; state: BuddyState; since: number | null; finish: BuddyFinish | null }
export type BuddySnapshot = { feed: string; rev: number; ready: boolean; sessions: BuddySession[] }
export type ConnectionStatus = "connected" | "connecting" | "reconnecting" | "disconnected"

/** One inbox row, reduced to what the rules read. `key` stays in the page; Rust only ever sees a token. */
export type FeedEntry = {
  key: string
  server: string
  status: UpstreamStatus
  since: number | undefined
  archived: boolean
  /** The session is on screen in a focused window, so the person has already seen how its run ended. */
  onScreen: boolean
}

/**
 * Upstream's `failed`, `done` and `ready` hang on read state and on session metadata that describes the previous run
 * for a moment after a new one ends, so all three read as idle; how a run ended comes from live events instead.
 */
export function buddyState(status: UpstreamStatus): BuddyState {
  if (status === "approval" || status === "input" || status === "working") return status
  return "idle"
}

/** Archived rows are left out unless they are waiting on the person, as the sidebar still shows those. */
export function shown(entry: Pick<FeedEntry, "archived" | "status">) {
  return !entry.archived || entry.status === "approval" || entry.status === "input"
}

// Epoch milliseconds as a whole number, since Rust reads an i64. Anything else is unknown.
const epoch = (value: number | undefined) => (typeof value === "number" && Number.isFinite(value) ? Math.trunc(value) : null)

type Finish = { server: string; seq: number; outcome: Outcome }

/**
 * The latest run ending seen live per root session. `seq` counts across the whole feed, so the reducer can tell a new
 * ending from one it has already shown, even when a run starts and ends between two snapshots.
 */
export class Finishes {
  private seq = 0
  private map = new Map<string, Finish>()

  record(key: string, server: string, outcome: Outcome) {
    this.seq += 1
    this.map.set(key, { server, seq: this.seq, outcome })
  }

  get(key: string): BuddyFinish | undefined {
    const found = this.map.get(key)
    return found && { seq: found.seq, outcome: found.outcome }
  }

  clear(key: string) {
    return this.map.delete(key)
  }

  /** A server that drops its connection may miss the end of a run, so nothing it reported before is trusted. */
  forgetServer(server: string) {
    let changed = false
    for (const [key, finish] of this.map) if (finish.server === server && this.map.delete(key)) changed = true
    return changed
  }

  get size() {
    return this.map.size
  }
}

export type ExecutionKind = "started" | Outcome

/**
 * Applies one execution event for a session whose details are loaded. Sub-agents count as their parent, which is
 * busy while they run, so their own endings are ignored. Returns whether anything changed.
 */
export function applyExecution(finishes: Finishes, key: string, server: string, kind: ExecutionKind, parentID: string | undefined) {
  if (parentID) return false
  if (kind === "started") return finishes.clear(key)
  finishes.record(key, server, kind)
  return true
}

type HeldEvent = { server: string; sessionID: string; kind: ExecutionKind }

/**
 * Events for sessions whose details are not loaded yet, kept in arrival order: whether a session is a root decides
 * whether its ending counts, and only its details say so.
 */
export class Held {
  private list: HeldEvent[] = []

  push(server: string, sessionID: string, kind: ExecutionKind) {
    this.list.push({ server, sessionID, kind })
  }

  /** Distinct sessions still waiting, for the page to load. */
  pending() {
    const seen = new Map<string, { server: string; sessionID: string }>()
    for (const item of this.list) seen.set(`${item.server}\0${item.sessionID}`, { server: item.server, sessionID: item.sessionID })
    return [...seen.values()]
  }

  /** Removes and returns one session's events, oldest first. */
  take(server: string, sessionID: string) {
    const taken = this.list.filter((item) => item.server === server && item.sessionID === sessionID)
    if (taken.length) this.list = this.list.filter((item) => !(item.server === server && item.sessionID === sessionID))
    return taken.map((item) => item.kind)
  }

  forgetServer(server: string) {
    this.list = this.list.filter((item) => item.server !== server)
  }

  get size() {
    return this.list.length
  }
}

/**
 * Random tokens stand in for inbox keys, which hold the session id and, for HTTP servers, the server URL. The map stays
 * in the page; a token is stable for as long as its row is listed.
 */
export class Tokens {
  private byKey = new Map<string, string>()
  private byToken = new Map<string, string>()

  constructor(private mint: () => string) {}

  token(key: string) {
    const known = this.byKey.get(key)
    if (known) return known
    let token = this.mint()
    while (this.byToken.has(token)) token = this.mint()
    this.byKey.set(key, token)
    this.byToken.set(token, key)
    return token
  }

  key(token: string) {
    return this.byToken.get(token)
  }

  /** Forgets rows no longer listed, so a stale token opens nothing. */
  retain(keys: Set<string>) {
    for (const [key, token] of this.byKey) {
      if (keys.has(key)) continue
      this.byKey.delete(key)
      this.byToken.delete(token)
    }
  }
}

export type Built = { ready: boolean; sessions: BuddySession[]; commit: () => void }

/**
 * The sessions part of a snapshot. A finish goes out only once the session's family is idle. A finish the person is
 * already looking at is acknowledged: a failure is dropped at once, so it never droops, and a success is sent once and
 * then dropped by `commit`, so it still hops.
 */
export function buildSessions(entries: FeedEntry[], ready: boolean, finishes: Finishes, tokens: Tokens): Built {
  const seenOnScreen: string[] = []
  const listed = new Set<string>()
  const sessions: BuddySession[] = []

  for (const entry of entries) {
    if (!shown(entry)) continue
    listed.add(entry.key)
    const state = buddyState(entry.status)
    let finish = finishes.get(entry.key)

    if (finish && entry.onScreen) {
      if (finish.outcome !== "succeeded") {
        finishes.clear(entry.key)
        finish = undefined
      } else if (state === "idle") seenOnScreen.push(entry.key)
    }

    sessions.push({
      token: tokens.token(entry.key),
      state,
      since: epoch(entry.since),
      finish: state === "idle" && finish ? finish : null,
    })
  }

  tokens.retain(listed)
  // Upstream sorts rows by last update, which shifts on every message; a fixed order keeps equal states equal.
  sessions.sort((a, b) => (a.token < b.token ? -1 : a.token > b.token ? 1 : 0))

  return {
    ready,
    sessions: ready ? sessions : [],
    commit: () => seenOnScreen.forEach((key) => finishes.clear(key)),
  }
}

/** Equal apart from `feed` and `rev`, so sending it again would tell Rust nothing. */
export function sameState(a: Pick<BuddySnapshot, "ready" | "sessions"> | undefined, b: Pick<BuddySnapshot, "ready" | "sessions">) {
  return !!a && a.ready === b.ready && JSON.stringify(a.sessions) === JSON.stringify(b.sessions)
}

type GateEntry = { connected: boolean; hydrated: boolean; read: number }

/**
 * Which servers the buddy may speak for. A server counts only while connected and once its list of running sessions has
 * been read since it (re)connected; before that, its sessions can show a run that ended while it was away.
 */
export class ServerGate {
  private map = new Map<string, GateEntry>()
  private reads = 0

  /** A connection status, as it changes. Returns true when the server just dropped, so its finishes are forgotten. */
  status(server: string, status: ConnectionStatus) {
    const known = this.map.get(server)
    const connected = status === "connected"
    // Connected the moment the feed starts: the app's own first load is covered by the inbox's loading state.
    if (!known) {
      this.map.set(server, { connected, hydrated: connected, read: 0 })
      return false
    }
    if (connected) {
      known.connected = true
      return false
    }
    const dropped = known.connected || known.hydrated
    this.map.set(server, { connected: false, hydrated: false, read: 0 })
    return dropped
  }

  /** The server's event stream (re)started; returns the id of the read that will vouch for it. */
  connectedEvent(server: string) {
    this.reads += 1
    const known = this.map.get(server)
    this.map.set(server, { connected: known?.connected ?? false, hydrated: false, read: this.reads })
    return this.reads
  }

  /** The read started for that connection has settled. Returns whether the server became usable. */
  readSettled(server: string, read: number) {
    const known = this.map.get(server)
    if (!known || known.read !== read || known.hydrated) return false
    known.hydrated = true
    return known.connected
  }

  included(server: string) {
    const known = this.map.get(server)
    return !!known && known.connected && known.hydrated
  }

  forget(server: string) {
    this.map.delete(server)
  }
}

/** Not ready while the first load settles or while no server can be trusted; Rust then shows "not connected". */
export function feedReady(loading: boolean, includedServers: number) {
  return !loading && includedServers > 0
}

export const SEND_GAP_MS = 50

export type Sender = { request: () => void; dispose: () => void }

/**
 * Sends on change: the first change of a burst goes out at once (a hidden page runs timers only every 2 s or so, so it
 * is never queued behind one), at most once per 50 ms after that, one call in flight, and never a snapshot equal to the
 * last one sent apart from `rev`. Each snapshot is built when it is sent, so it is always the latest state.
 */
export function createSender(options: {
  feed: string
  now: () => number
  wait: (ms: number, fn: () => void) => () => void
  build: () => Built
  send: (snapshot: BuddySnapshot) => Promise<unknown>
  failed?: (error: unknown) => void
}): Sender {
  let rev = 0
  let last: Pick<BuddySnapshot, "ready" | "sessions"> | undefined
  let lastAt = -Infinity
  let pending = false
  let inFlight = false
  let cancel: (() => void) | undefined
  let disposed = false

  const pump = () => {
    if (disposed || inFlight || !pending) return
    const gap = options.now() - lastAt
    if (gap < SEND_GAP_MS) {
      if (!cancel)
        cancel = options.wait(SEND_GAP_MS - gap, () => {
          cancel = undefined
          pump()
        })
      return
    }
    pending = false
    const built = options.build()
    if (sameState(last, built)) {
      built.commit()
      return
    }
    rev += 1
    const snapshot: BuddySnapshot = { feed: options.feed, rev, ready: built.ready, sessions: built.sessions }
    lastAt = options.now()
    inFlight = true
    options.send(snapshot).then(
      () => {
        last = snapshot
        built.commit()
      },
      (error) => options.failed?.(error),
    ).finally(() => {
      inFlight = false
      pump()
    })
  }

  return {
    request() {
      pending = true
      pump()
    },
    dispose() {
      disposed = true
      cancel?.()
      cancel = undefined
    },
  }
}

/** A random id for a feed or a token. */
export function randomId() {
  const bytes = new Uint8Array(12)
  crypto.getRandomValues(bytes)
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("")
}

export type BuddyMode = "off" | "compact" | "buddy"

/** Anything unexpected reads as off. */
export function parseMode(value: unknown): BuddyMode {
  return value === "compact" || value === "buddy" ? value : "off"
}
