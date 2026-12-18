import { describe, expect, test } from "bun:test"
import {
  DEFAULT_ROUTING_CONFIG,
  MAX_SUMMARY_BYTES,
  type RoutingConfig,
} from "./contracts.js"
import {
  executeDelegateTask,
  executeTaskCancel,
  truncateUtf8,
  type AgentRecord,
  type DelegationDeps,
  type SessionRecord,
} from "./delegation.js"
import { createSubagentBeforeHook } from "./subagent-hook.js"
import { setupDelegationPlugin, type PluginContext } from "./index.js"

function makeHarness(initialConfig: RoutingConfig = DEFAULT_ROUTING_CONFIG) {
  let config = initialConfig
  const sessions = new Map<string, SessionRecord>()
  const storage = new Map<string, unknown>()
  const prompts: Array<{ sessionID: string; text: string }> = []
  const interrupted: string[] = []
  const active = new Set<string>()
  let waitResolver: (() => void) | undefined
  let contextMessages: Array<Record<string, unknown>> = [
    { type: "assistant", content: [{ type: "text", text: "Done with task." }] },
  ]

  sessions.set("ses_parent", {
    id: "ses_parent",
    title: "Parent",
    agent: "build",
    model: { providerID: "buddy", id: "fake", variant: "medium" },
    permissions: [{ action: "*", resource: "*", effect: "allow" }],
  })

  const agents: AgentRecord[] = [
    { id: "build", name: "Build", mode: "primary", permissions: [] },
    {
      id: "explore",
      name: "Explore",
      mode: "subagent",
      permissions: [{ action: "shell", resource: "*", effect: "deny" }],
    },
    { id: "general", name: "General", mode: "all", permissions: [] },
  ]

  const models = [
    { providerID: "buddy", id: "fake", status: "active" as const, enabled: true, type: "chat" },
    { providerID: "buddy", id: "fake-2", status: "active" as const, enabled: true, type: "chat" },
  ]

  const deps: DelegationDeps = {
    session: {
      async get({ sessionID }) {
        return sessions.get(sessionID)
      },
      async list({ parentID }) {
        const data = [...sessions.values()].filter((s) => (parentID ? s.parentID === parentID : true))
        return { data }
      },
      async create(input) {
        const rec: SessionRecord = {
          id: input.id ?? "ses_generated",
          parentID: input.parentID,
          title: input.title,
          agent: input.agent,
          model: input.model,
          metadata: input.metadata,
          permissions: input.permissions,
        }
        sessions.set(rec.id, rec)
        active.add(rec.id)
        return rec
      },
      async prompt(input) {
        prompts.push(input)
      },
      async wait() {
        return new Promise<void>((resolve) => {
          waitResolver = resolve
        })
      },
      async context() {
        return contextMessages
      },
      async interrupt({ sessionID }) {
        interrupted.push(sessionID)
        const wasActive = active.delete(sessionID)
        return { interrupted: wasActive }
      },
    },
    agent: { async list() { return { data: agents } } },
    model: { async list() { return { data: models } } },
    storage: {
      async get(key) { return storage.get(key) },
      async set(key, value) { storage.set(key, value) },
    },
    getConfig: async () => config,
    now: () => 1_700_000_000_000,
  }

  return {
    deps,
    sessions,
    storage,
    prompts,
    interrupted,
    active,
    setConfig: (c: RoutingConfig) => { config = c },
    resolveWait: () => waitResolver?.(),
    setContextMessages: (m: Array<Record<string, unknown>>) => { contextMessages = m },
  }
}

describe("executeDelegateTask", () => {
  test("creates child with deterministic ID, metadata.subagent, narrowed permissions, and replays receipt without re-routing", async () => {
    const h = makeHarness({
      mode: "auto",
      rules: [
        {
          id: "r1",
          role: "review",
          model: { providerID: "buddy", id: "fake-2", variant: "high" },
          reason: "Use fake-2 for review",
        },
      ],
    })

    let routeCalls = 0
    const depsWithSpy: DelegationDeps = {
      ...h.deps,
      route: async (input) => {
        routeCalls += 1
        return {
          agent: "explore",
          model: { providerID: "buddy", id: "fake-2", variant: "high" },
          reason: "Use fake-2 for review",
          routerVersion: "static-v1",
        }
      },
    }

    const first = await executeDelegateTask(
      {
        task: "Review permissions",
        role: "review",
        title: "Perm review",
        clientRequestId: "req-123",
      },
      "ses_parent",
      depsWithSpy,
    )

    expect(first.replayed).toBe(false)
    expect(first.status).toBe("running")
    expect(first.sessionID.startsWith("ses_del_")).toBe(true)
    expect(first.model).toEqual({ providerID: "buddy", id: "fake-2", variant: "high" })
    expect(routeCalls).toBe(1)

    const child = h.sessions.get(first.sessionID)!
    expect(child.parentID).toBe("ses_parent")
    expect((child.metadata?.subagent as Record<string, unknown>)?.routingReason).toBe("Use fake-2 for review")
    // Child agent's shell deny must be re-asserted at the end.
    expect(child.permissions?.[child.permissions.length - 1]).toEqual({
      action: "shell",
      resource: "*",
      effect: "deny",
    })

    // Retry with same clientRequestId must replay without re-routing or creating a second child.
    const second = await executeDelegateTask(
      {
        task: "Review permissions",
        role: "review",
        clientRequestId: "req-123",
      },
      "ses_parent",
      depsWithSpy,
    )
    expect(second.replayed).toBe(true)
    expect(second.sessionID).toBe(first.sessionID)
    expect(second.model).toEqual(first.model)
    expect(routeCalls).toBe(1)
    expect(h.prompts.length).toBe(1)
  })

  test("wait mode returns summary on completion and NEVER cancels on timeout", async () => {
    const h = makeHarness()

    const timedOut = await executeDelegateTask(
      { task: "Slow task", mode: "wait", timeoutMs: 100 },
      "ses_parent",
      h.deps,
    )
    expect(timedOut.status).toBe("timed_out")
    expect(h.interrupted).toEqual([])

    const p = executeDelegateTask(
      { task: "Fast task", mode: "wait", timeoutMs: 5000 },
      "ses_parent",
      h.deps,
    )
    await new Promise((r) => setTimeout(r, 15))
    h.resolveWait()
    const done = await p
    expect(done.status).toBe("completed")
    expect(done.summary).toBe("Done with task.")
  })

  test("truncates long summaries to 16 KB UTF-8 cap", () => {
    const big = "é".repeat(20_000)
    const truncated = truncateUtf8(big)
    expect(new TextEncoder().encode(truncated).length).toBeLessThanOrEqual(MAX_SUMMARY_BYTES)
    expect(truncated.endsWith("...[truncated]")).toBe(true)
  })

  test("enforces depth limit", async () => {
    const h = makeHarness({ mode: "inherit", rules: [], maxDepth: 1 })
    h.sessions.set("ses_child_1", {
      id: "ses_child_1",
      parentID: "ses_parent",
      model: { providerID: "buddy", id: "fake" },
    })

    await expect(
      executeDelegateTask({ task: "Nested" }, "ses_child_1", h.deps),
    ).rejects.toThrow(/depth limit reached/)
  })
})

describe("executeTaskCancel", () => {
  test("cancels descendants post-order and rejects non-descendants", async () => {
    const h = makeHarness()
    h.sessions.set("ses_c1", { id: "ses_c1", parentID: "ses_parent" })
    h.sessions.set("ses_gc1", { id: "ses_gc1", parentID: "ses_c1" })
    h.sessions.set("ses_gc2", { id: "ses_gc2", parentID: "ses_c1" })
    h.sessions.set("ses_other", { id: "ses_other" })
    h.active.add("ses_c1")
    h.active.add("ses_gc1")
    // ses_gc2 is already idle

    await expect(executeTaskCancel({ sessionID: "ses_other" }, "ses_parent", h.deps)).rejects.toThrow(
      /not a descendant/,
    )
    await expect(executeTaskCancel({ sessionID: "ses_parent" }, "ses_parent", h.deps)).rejects.toThrow(
      /cannot cancel the calling session/,
    )

    const res = await executeTaskCancel({ sessionID: "ses_c1" }, "ses_parent", h.deps)
    expect(h.interrupted).toEqual(["ses_gc1", "ses_gc2", "ses_c1"])
    expect(res.cancelled).toEqual(["ses_gc1", "ses_c1"])
    expect(res.alreadyIdle).toEqual(["ses_gc2"])
  })
})

describe("createSubagentBeforeHook", () => {
  test("auto-routes subagent tool when mode is auto and model is omitted", async () => {
    const h = makeHarness({
      mode: "auto",
      rules: [
        {
          id: "test-rule",
          taskRegex: "benchmark",
          model: { providerID: "buddy", id: "fake-2", variant: "high" },
        },
      ],
    })
    const hook = createSubagentBeforeHook(h.deps)

    const event = {
      tool: "subagent",
      sessionID: "ses_parent",
      input: { agent: "explore", description: "Run benchmark", prompt: "Run benchmark suite" },
    }
    await hook(event)
    expect((event.input as Record<string, unknown>).model).toBe("buddy/fake-2#high")

    // Explicit model is preserved.
    const explicitEvent = {
      tool: "subagent",
      sessionID: "ses_parent",
      input: { agent: "explore", description: "Explicit", prompt: "benchmark", model: "buddy/fake" },
    }
    await hook(explicitEvent)
    expect((explicitEvent.input as Record<string, unknown>).model).toBe("buddy/fake")

    // Mode inherit leaves input untouched.
    h.setConfig({ mode: "inherit", rules: [] })
    const inheritEvent = {
      tool: "subagent",
      sessionID: "ses_parent",
      input: { agent: "explore", description: "No route", prompt: "benchmark" },
    }
    await hook(inheritEvent)
    expect((inheritEvent.input as Record<string, unknown>).model).toBeUndefined()
  })
})

describe("setupDelegationPlugin", () => {
  test("registers RPC config handlers, delegate_task, task_cancel, and execute.before hook", async () => {
    const h = makeHarness()
    const addedTools: string[] = []
    let rpcHandlers: { getConfig: () => Promise<RoutingConfig>; setConfig: (v: unknown) => Promise<RoutingConfig> } | undefined
    let hookRegistered = false

    const ctx: PluginContext = {
      storage: h.deps.storage,
      session: h.deps.session,
      agent: h.deps.agent,
      model: h.deps.model,
      tool: {
        async transform(cb) {
          cb({
            add(tool) {
              addedTools.push(tool.name)
            },
          })
        },
        async hook(name) {
          if (name === "execute.before") hookRegistered = true
        },
      },
      rpc: {
        async register(_def, handlers) {
          rpcHandlers = handlers
        },
      },
    }

    await setupDelegationPlugin(ctx)
    expect(addedTools).toEqual(["delegate_task", "task_cancel"])
    expect(hookRegistered).toBe(true)
    expect(rpcHandlers).toBeDefined()

    const initial = await rpcHandlers!.getConfig()
    expect(initial.mode).toBe("inherit")

    const updated = await rpcHandlers!.setConfig({
      mode: "auto",
      rules: [{ id: "r1", role: "review", model: { providerID: "buddy", id: "fake-2", variant: "high" } }],
    })
    expect(updated.mode).toBe("auto")
    expect(updated.rules.length).toBe(1)

    const reloaded = await rpcHandlers!.getConfig()
    expect(reloaded.mode).toBe("auto")
    expect(reloaded.rules[0].model.variant).toBe("high")
  })
})
