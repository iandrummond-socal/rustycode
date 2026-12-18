import { describe, expect, test } from "bun:test"
import {
  DEFAULT_ROUTING_CONFIG,
  DELEGATION_RPC_ID,
  ROUTING_MODES,
  TASK_ROLES,
  addRoutingRule,
  formatModelLabel,
  loadLocalRoutingConfig,
  normalizeRoutingConfig,
  removeRoutingRule,
  saveLocalRoutingConfig,
  toggleRoutingRule,
  type StorageTransport,
} from "./config"
import * as pluginContracts from "../../../delegation-plugin/src/contracts"

describe("routing config", () => {
  test("stays in contract parity with delegation-plugin", () => {
    expect(DELEGATION_RPC_ID).toBe(pluginContracts.DELEGATION_RPC_ID)
    expect(ROUTING_MODES).toEqual(pluginContracts.ROUTING_MODES)
    expect(TASK_ROLES).toEqual(pluginContracts.TASK_ROLES)
    expect(DEFAULT_ROUTING_CONFIG).toEqual(pluginContracts.DEFAULT_ROUTING_CONFIG)
  })

  test("normalizes invalid input safely and preserves model variants", () => {
    expect(normalizeRoutingConfig(null)).toEqual(DEFAULT_ROUTING_CONFIG)
    const cfg = normalizeRoutingConfig({
      mode: "auto",
      defaultModel: { providerID: "openai", id: "gpt-5", variant: "high" },
      rules: [
        {
          id: "r1",
          role: "review",
          taskRegex: "auth",
          model: { providerID: "openai", id: "gpt-5", variant: "high" },
        },
        { id: "", model: { providerID: "openai", id: "gpt-5" } },
      ],
    })
    expect(cfg.mode).toBe("auto")
    expect(cfg.defaultModel).toEqual({ providerID: "openai", id: "gpt-5", variant: "high" })
    expect(cfg.rules.length).toBe(1)
    expect(formatModelLabel(cfg.defaultModel)).toBe("openai/gpt-5#high")
  })

  test("adds, toggles, removes rules and persists through StorageTransport", async () => {
    const store = new Map<string, Record<string, string>>()
    const transport: StorageTransport = {
      async read(name) {
        return store.get(name) ?? {}
      },
      async write(name, key, value) {
        store.set(name, { ...(store.get(name) ?? {}), [key]: value })
      },
    }

    let cfg = await loadLocalRoutingConfig(transport)
    expect(cfg.mode).toBe("inherit")

    cfg = addRoutingRule(
      { ...cfg, mode: "auto" },
      { id: "r1", role: "test", model: { providerID: "buddy", id: "fake-2", variant: "low" } },
    )
    cfg = toggleRoutingRule(cfg, "r1")
    expect(cfg.rules[0].enabled).toBe(false)

    await saveLocalRoutingConfig(cfg, transport)
    const reloaded = await loadLocalRoutingConfig(transport)
    expect(reloaded.mode).toBe("auto")
    expect(reloaded.rules[0].enabled).toBe(false)
    expect(reloaded.rules[0].model.variant).toBe("low")

    const afterRemove = removeRoutingRule(reloaded, "r1")
    expect(afterRemove.rules.length).toBe(0)
  })
})
