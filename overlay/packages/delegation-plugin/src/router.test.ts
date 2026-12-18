import { describe, expect, test } from "bun:test"
import { ROUTER_VERSION, type RoutingRule } from "./contracts.js"
import { routeTask, type RouterAgentInfo, type RouterModelInfo } from "./router.js"

const agents: RouterAgentInfo[] = [
  { id: "build", name: "Build", mode: "primary" },
  {
    id: "explore",
    name: "Explore",
    mode: "subagent",
    model: { providerID: "openai", id: "gpt-5-mini", variant: "low" },
  },
  { id: "general", name: "General", mode: "all" },
]

const models: RouterModelInfo[] = [
  { providerID: "openai", id: "gpt-5", status: "active", enabled: true, type: "chat" },
  { providerID: "openai", id: "gpt-5-mini", status: "active", enabled: true, type: "chat" },
  { providerID: "openai", id: "old-model", status: "deprecated", enabled: true, type: "chat" },
  { providerID: "openai", id: "disabled-model", status: "active", enabled: false, type: "chat" },
  { providerID: "openai", id: "img-1", status: "active", enabled: true, type: "image" },
]

describe("routeTask", () => {
  test("matches ordered rules by role and taskRegex and preserves variant", async () => {
    const rules: RoutingRule[] = [
      {
        id: "deprecated-rule",
        role: "review",
        model: { providerID: "openai", id: "old-model" },
      },
      {
        id: "review-rule",
        role: "review",
        taskRegex: "security|audit",
        model: { providerID: "openai", id: "gpt-5", variant: "high" },
        reason: "Security review uses high reasoning",
      },
    ]

    const result = await routeTask({
      task: "Run a security audit on auth middleware",
      role: "review",
      agents,
      models,
      rules,
    })

    expect(result).toEqual({
      agent: "explore",
      model: { providerID: "openai", id: "gpt-5", variant: "high" },
      reason: "Security review uses high reasoning",
      routerVersion: ROUTER_VERSION,
    })
  })

  test("skips disabled rules and non-chat / disabled models and falls back to agent.model", async () => {
    const rules: RoutingRule[] = [
      { id: "off", enabled: false, model: { providerID: "openai", id: "gpt-5" } },
      { id: "disabled-m", model: { providerID: "openai", id: "disabled-model" } },
      { id: "image-m", model: { providerID: "openai", id: "img-1" } },
    ]

    const result = await routeTask({
      task: "Inspect codebase",
      agents,
      models,
      rules,
      parentModel: { providerID: "openai", id: "gpt-5" },
    })

    expect(result.agent).toBe("explore")
    expect(result.model).toEqual({ providerID: "openai", id: "gpt-5-mini", variant: "low" })
  })

  test("falls back to parentModel preserving variant when agent has no model", async () => {
    const result = await routeTask({
      task: "Implement helper",
      requestedAgent: "general",
      parentModel: { providerID: "openai", id: "gpt-5", variant: "medium" },
      agents,
      models,
      rules: [],
    })

    expect(result.agent).toBe("general")
    expect(result.model).toEqual({ providerID: "openai", id: "gpt-5", variant: "medium" })
  })

  test("rejects primary-only agent", async () => {
    await expect(
      routeTask({
        task: "Do work",
        requestedAgent: "build",
        agents,
        models,
        rules: [],
      }),
    ).rejects.toThrow(/cannot run as a subagent/)
  })

  test("handles invalid taskRegex without throwing", async () => {
    const result = await routeTask({
      task: "Something",
      agents,
      models,
      rules: [{ id: "bad", taskRegex: "[unclosed", model: { providerID: "openai", id: "gpt-5" } }],
    })
    expect(result.model.id).toBe("gpt-5-mini")
  })
})
