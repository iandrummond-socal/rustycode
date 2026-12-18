import { describe, expect, test } from "bun:test"
import { existsSync, readFileSync } from "node:fs"
import path from "node:path"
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
  buddyState,
  sameState,
  shown,
  type Built,
  type BuddySnapshot,
  type FeedEntry,
  type UpstreamStatus,
} from "./rules"

const counter = () => {
  let n = 0
  return () => `t${++n}`
}

const entry = (id: string, status: UpstreamStatus, extra: Partial<FeedEntry> = {}): FeedEntry => ({
  key: `local\0${id}`,
  server: "local",
  status,
  since: 1_700_000_000_000,
  archived: false,
  onScreen: false,
  ...extra,
})

const build = (entries: FeedEntry[], finishes = new Finishes(), tokens = new Tokens(counter()), ready = true) =>
  buildSessions(entries, ready, finishes, tokens)

describe("mapping", () => {
  test("all six upstream statuses", () => {
    expect(buddyState("approval")).toBe("approval")
    expect(buddyState("input")).toBe("input")
    expect(buddyState("working")).toBe("working")
    expect(buddyState("failed")).toBe("idle")
    expect(buddyState("done")).toBe("idle")
    expect(buddyState("ready")).toBe("idle")
  })

  test("since is whole epoch milliseconds or null", () => {
    const out = build([entry("a", "working", { since: undefined }), entry("b", "working", { since: 12.7 })]).sessions
    expect(out.map((s) => s.since).sort()).toEqual([12, null])
  })

  test("archived rows are left out unless waiting", () => {
    expect(shown({ archived: true, status: "done" })).toBe(false)
    expect(shown({ archived: true, status: "working" })).toBe(false)
    expect(shown({ archived: true, status: "approval" })).toBe(true)
    expect(shown({ archived: true, status: "input" })).toBe(true)
    expect(shown({ archived: false, status: "ready" })).toBe(true)
    const out = build([entry("a", "done", { archived: true }), entry("b", "input", { archived: true })]).sessions
    expect(out.map((s) => s.state)).toEqual(["input"])
  })

  test("not ready sends no sessions", () => {
    expect(build([entry("a", "working")], undefined, undefined, false).sessions).toEqual([])
  })

  test("modes: buddy and compact are on, anything unknown is off", () => {
    expect(parseMode("buddy")).toBe("buddy")
    expect(parseMode("compact")).toBe("compact")
    expect(parseMode("Buddy")).toBe("off")
    expect(parseMode("Compact")).toBe("off")
    expect(parseMode("on")).toBe("off")
    expect(parseMode(undefined)).toBe("off")
  })
})

describe("finishes", () => {
  test("a sub-agent's finish never sets its parent's", () => {
    const finishes = new Finishes()
    expect(applyExecution(finishes, "local\0child", "local", "succeeded", "parent")).toBe(false)
    expect(applyExecution(finishes, "local\0parent", "local", "failed", "parent")).toBe(false)
    expect(finishes.size).toBe(0)
    expect(build([entry("parent", "done")], finishes).sessions[0].finish).toBeNull()
  })

  test("a stale success, then started, then failed reports failed", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    applyExecution(finishes, "local\0a", "local", "started", undefined)
    expect(finishes.get("local\0a")).toBeUndefined()
    applyExecution(finishes, "local\0a", "local", "failed", undefined)
    // Upstream still says done for a moment (outcome of the previous run); the event wins.
    expect(build([entry("a", "done")], finishes).sessions[0].finish).toEqual({ seq: 2, outcome: "failed" })
  })

  test("started and finished in one batch still reports the finish", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "started", undefined)
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    expect(build([entry("a", "ready")], finishes).sessions[0].finish).toEqual({ seq: 1, outcome: "succeeded" })
  })

  test("a finish goes out only once the family is idle", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    expect(build([entry("a", "working")], finishes).sessions[0].finish).toBeNull()
    expect(build([entry("a", "approval")], finishes).sessions[0].finish).toBeNull()
    expect(build([entry("a", "done")], finishes).sessions[0].finish).toEqual({ seq: 1, outcome: "succeeded" })
  })

  test("seq counts across the whole feed", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    applyExecution(finishes, "local\0b", "local", "interrupted", undefined)
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    expect(finishes.get("local\0a")).toEqual({ seq: 3, outcome: "succeeded" })
    expect(finishes.get("local\0b")).toEqual({ seq: 2, outcome: "interrupted" })
  })

  test("an event is held until the session's details load, in order", () => {
    const held = new Held()
    const finishes = new Finishes()
    held.push("local", "a", "started")
    held.push("remote", "a", "failed")
    held.push("local", "a", "succeeded")
    expect(held.pending()).toEqual([
      { server: "local", sessionID: "a" },
      { server: "remote", sessionID: "a" },
    ])
    // Details arrive: a root, so both events apply in arrival order.
    held.take("local", "a").forEach((kind) => applyExecution(finishes, "local\0a", "local", kind, undefined))
    expect(finishes.get("local\0a")?.outcome).toBe("succeeded")
    expect(held.size).toBe(1)
    // The other turns out to be a sub-agent: dropped without effect.
    held.take("remote", "a").forEach((kind) => applyExecution(finishes, "remote\0a", "remote", kind, "parent"))
    expect(finishes.get("remote\0a")).toBeUndefined()
    expect(held.size).toBe(0)
  })
})

describe("acknowledgement", () => {
  test("a failure on screen in a focused window is dropped before it is sent", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "failed", undefined)
    const out = build([entry("a", "failed", { onScreen: true })], finishes)
    expect(out.sessions[0].finish).toBeNull()
    expect(finishes.size).toBe(0)
  })

  test("a success on screen is sent once, then dropped", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    const tokens = new Tokens(counter())
    const first = build([entry("a", "done", { onScreen: true })], finishes, tokens)
    expect(first.sessions[0].finish).toEqual({ seq: 1, outcome: "succeeded" })
    first.commit()
    expect(build([entry("a", "done", { onScreen: true })], finishes, tokens).sessions[0].finish).toBeNull()
  })

  test("a success off screen stays until something else clears it", () => {
    const finishes = new Finishes()
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    build([entry("a", "done")], finishes).commit()
    expect(finishes.size).toBe(1)
  })
})

describe("readiness", () => {
  test("first load and no trusted server are not ready", () => {
    expect(feedReady(true, 1)).toBe(false)
    expect(feedReady(false, 0)).toBe(false)
    expect(feedReady(false, 2)).toBe(true)
  })

  test("a server connected when the feed starts is trusted at once", () => {
    const gate = new ServerGate()
    gate.status("local", "connected")
    expect(gate.included("local")).toBe(true)
  })

  test("disconnect forgets finishes; reconnect waits for the running list to be read again", () => {
    const gate = new ServerGate()
    const finishes = new Finishes()
    gate.status("local", "connected")
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)

    expect(gate.status("local", "reconnecting")).toBe(true)
    finishes.forgetServer("local")
    expect(finishes.size).toBe(0)
    expect(gate.included("local")).toBe(false)
    // The stream publishes server.connected before the status reads connected.
    const read = gate.connectedEvent("local")
    expect(gate.included("local")).toBe(false)
    gate.status("local", "connected")
    expect(gate.included("local")).toBe(false)
    expect(gate.readSettled("local", read)).toBe(true)
    expect(gate.included("local")).toBe(true)
  })

  test("a read from an older connection does not vouch for a newer one", () => {
    const gate = new ServerGate()
    gate.status("local", "connecting")
    const old = gate.connectedEvent("local")
    gate.status("local", "connected")
    gate.status("local", "reconnecting")
    const fresh = gate.connectedEvent("local")
    gate.status("local", "connected")
    expect(gate.readSettled("local", old)).toBe(false)
    expect(gate.included("local")).toBe(false)
    expect(gate.readSettled("local", fresh)).toBe(true)
  })

  test("a disconnected remote beside a connected local server", () => {
    const gate = new ServerGate()
    const finishes = new Finishes()
    gate.status("local", "connected")
    gate.status("remote", "connected")
    applyExecution(finishes, "local\0a", "local", "succeeded", undefined)
    applyExecution(finishes, "remote\0b", "remote", "succeeded", undefined)
    expect(gate.status("remote", "disconnected")).toBe(true)
    finishes.forgetServer("remote")
    expect(finishes.get("local\0a")).toBeDefined()
    expect(finishes.get("remote\0b")).toBeUndefined()
    const included = ["local", "remote"].filter((s) => gate.included(s))
    expect(included).toEqual(["local"])
    expect(feedReady(false, included.length)).toBe(true)
  })

  test("a server never connected stays out", () => {
    const gate = new ServerGate()
    gate.status("remote", "connecting")
    expect(gate.status("remote", "reconnecting")).toBe(false)
    expect(gate.included("remote")).toBe(false)
  })
})

describe("tokens", () => {
  test("stable per row, never the key, forgotten when the row goes", () => {
    const tokens = new Tokens(counter())
    const a = tokens.token("local\0a")
    expect(tokens.token("local\0a")).toBe(a)
    expect(tokens.key(a)).toBe("local\0a")
    tokens.retain(new Set())
    expect(tokens.key(a)).toBeUndefined()
  })

  test("a colliding mint is retried", () => {
    const values = ["x", "x", "y"]
    const tokens = new Tokens(() => values.shift()!)
    expect(tokens.token("a")).toBe("x")
    expect(tokens.token("b")).toBe("y")
  })
})

describe("sending", () => {
  const harness = () => {
    let clock = 1_000
    const timers: { at: number; fn: () => void; live: boolean }[] = []
    const sent: BuddySnapshot[] = []
    const calls: (() => void)[] = []
    let state: Built = { ready: true, sessions: [], commit: () => {} }
    const sender = createSender({
      feed: "f",
      now: () => clock,
      wait: (ms, fn) => {
        const timer = { at: clock + ms, fn, live: true }
        timers.push(timer)
        return () => (timer.live = false)
      },
      build: () => state,
      send: (snapshot) => {
        sent.push(snapshot)
        return new Promise<void>((resolve) => calls.push(resolve))
      },
    })
    const flush = () => new Promise((resolve) => setTimeout(resolve, 0))
    return {
      sender,
      sent,
      set: (next: Partial<Built>) => (state = { ...state, ...next }),
      advance: (ms: number) => {
        clock += ms
        timers.filter((t) => t.live && t.at <= clock).forEach((t) => ((t.live = false), t.fn()))
      },
      answer: async () => {
        calls.shift()?.()
        await flush()
      },
      timers,
    }
  }

  test("the first change goes out at once, never behind a timer", () => {
    const h = harness()
    h.sender.request()
    expect(h.sent.length).toBe(1)
    expect(h.timers.length).toBe(0)
    expect(h.sent[0]).toEqual({ feed: "f", rev: 1, ready: true, sessions: [] })
  })

  test("one call in flight, at most one per 50 ms, latest state wins", async () => {
    const h = harness()
    h.sender.request()
    h.set({ ready: false })
    h.sender.request()
    h.set({ ready: true, sessions: [{ token: "t1", state: "working", since: null, finish: null }] })
    h.sender.request()
    expect(h.sent.length).toBe(1)
    await h.answer()
    // Answered within 50 ms: waits out the gap.
    expect(h.sent.length).toBe(1)
    h.advance(50)
    expect(h.sent.length).toBe(2)
    expect(h.sent[1].rev).toBe(2)
    expect(h.sent[1].sessions[0].state).toBe("working")
  })

  test("a snapshot equal apart from rev is not sent", async () => {
    const h = harness()
    h.sender.request()
    await h.answer()
    h.advance(100)
    h.sender.request()
    expect(h.sent.length).toBe(1)
    expect(sameState({ ready: true, sessions: [] }, { ready: true, sessions: [] })).toBe(true)
    expect(sameState(undefined, { ready: true, sessions: [] })).toBe(false)
  })

  test("commit runs only after Rust has the snapshot", async () => {
    const h = harness()
    let committed = 0
    h.set({ commit: () => committed++ })
    h.sender.request()
    expect(committed).toBe(0)
    await h.answer()
    expect(committed).toBe(1)
  })

  test("dispose stops a waiting send", async () => {
    const h = harness()
    h.sender.request()
    await h.answer()
    h.set({ ready: false })
    h.sender.request()
    h.sender.dispose()
    h.advance(100)
    expect(h.sent.length).toBe(1)
  })
})

describe("privacy", () => {
  test("no title, path, id, server URL or password reaches the snapshot", () => {
    const markers = ["MARK-TITLE", "MARK-PATH", "MARK-ID", "http://MARK-URL:4096", "MARK-PASSWORD"]
    const finishes = new Finishes()
    const rows = (["approval", "input", "working", "failed", "done", "ready"] as const).map((status, i) => {
      const key = `http://MARK-URL:4096\0MARK-ID-${i}`
      applyExecution(finishes, key, "http://MARK-URL:4096", "failed", undefined)
      // Extra fields stand in for the inbox row the page reads them from; the rules must not copy them.
      return {
        ...entry(`MARK-ID-${i}`, status),
        key,
        server: "http://MARK-URL:4096",
        title: "MARK-TITLE",
        directory: "/Users/MARK-PATH",
        password: "MARK-PASSWORD",
      } as FeedEntry
    })
    const built = buildSessions(rows, true, finishes, new Tokens(() => Math.random().toString(36).slice(2)))
    const text = JSON.stringify({ feed: "f", rev: 1, ready: built.ready, sessions: built.sessions })
    expect(built.sessions.length).toBe(6)
    for (const marker of markers) expect(text).not.toContain(marker)
    expect(text).not.toContain("MARK")
  })

  test("the feed never answers, approves, dismisses or marks anything read", () => {
    const forbidden = ["permission.reply", ".decide", "markViewed", "markRead"]
    for (const file of ["index.ts", "rules.ts"]) {
      const source = readFileSync(path.join(import.meta.dir, file), "utf8")
      for (const name of forbidden) expect(source).not.toContain(name)
    }
  })
})

// The fixture is shared with the Rust tests (src-tauri/src/buddy), so a change of shape on either side goes red.
const findFixture = () => {
  let dir = import.meta.dir
  for (let i = 0; i < 10; i++) {
    const candidate = path.join(dir, "src-tauri/src/buddy/fixtures/snapshot.json")
    if (existsSync(candidate)) return candidate
    dir = path.dirname(dir)
  }
  throw new Error("src-tauri/src/buddy/fixtures/snapshot.json not found above this test")
}

const fixtureSnapshot = (): BuddySnapshot => {
  const finishes = new Finishes()
  applyExecution(finishes, "local\0done", "local", "succeeded", undefined)
  applyExecution(finishes, "local\0broke", "local", "failed", undefined)
  applyExecution(finishes, "local\0stopped", "local", "interrupted", undefined)
  const rows = [
    entry("ask", "approval", { since: 1_700_000_000_000 }),
    entry("question", "input", { since: 1_700_000_100_000 }),
    entry("busy", "working", { since: undefined }),
    entry("done", "done", { since: 1_700_000_200_000 }),
    entry("broke", "failed", { since: 1_700_000_300_000 }),
    entry("stopped", "ready", { since: 1_700_000_400_000 }),
  ]
  const built = buildSessions(rows, true, finishes, new Tokens(counter()))
  return { feed: "feed-fixture", rev: 7, ready: built.ready, sessions: built.sessions }
}

const findRepoRoot = () => {
  let dir = import.meta.dir
  for (let i = 0; i < 10; i++) {
    if (existsSync(path.join(dir, "src-tauri")) && existsSync(path.join(dir, "overlay"))) return dir
    dir = path.dirname(dir)
  }
  throw new Error("repo root not found above this test")
}

describe("contract", () => {
  test("fixtures/snapshot.json equals what the rules produce for a fixed input", () => {
    const file = JSON.parse(readFileSync(findFixture(), "utf8"))
    expect(file).toEqual(fixtureSnapshot())
  })

  test("the page and Rust agree on buddy commands, events and probe registration", () => {
    const root = findRepoRoot()
    const ts = readFileSync(path.join(root, "overlay/packages/tauri-web/src/buddy/index.ts"), "utf8")
    const mod = readFileSync(path.join(root, "src-tauri/src/buddy/mod.rs"), "utf8")
    const lib = readFileSync(path.join(root, "src-tauri/src/lib.rs"), "utf8")
    const rust = `${mod}\n${lib}`

    for (const command of ["buddy_snapshot", "buddy_mode"]) {
      expect(ts).toContain(command)
      expect(rust).toContain(command)
    }
    for (const event of ["buddy-open", "buddy-mode", "buddy-open-result"]) {
      expect(ts).toContain(event)
      expect(rust).toContain(event)
    }
    expect(lib).toContain("buddy_probe_tick")
    for (const source of [ts, mod, lib]) {
      expect(source).not.toMatch(/\bpet[_-]/)
    }
  })
})
