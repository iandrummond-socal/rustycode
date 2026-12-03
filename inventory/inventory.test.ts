import { describe, expect, test } from "bun:test"
import { drift, extractRendererCalls, loadTiers, upstreamTags } from "./inventory"

describe("bridge inventory", () => {
  test("extractor finds enough tags (guards against a regex matching nothing)", () => {
    const u = upstreamTags()
    expect(u.rpc.length).toBeGreaterThanOrEqual(60)
    expect(u.events.length).toBeGreaterThanOrEqual(15)
    expect(u.stream).toEqual(["DesktopEvents"])
  })

  test("contract drift: upstream tags equal tiers.json keys", () => {
    expect(drift()).toEqual({ missing: [], extra: [] })
  })

  test("renderer coverage: a called tag is stubbed only on purpose", () => {
    const tiers = loadTiers()
    const known = new Set(Object.keys(tiers))
    for (const tag of extractRendererCalls()) {
      if (!known.has(tag)) continue // calls with other names (non-bridge helpers) are not bridge tags
      const entry = tiers[tag]!
      if (entry.tier === "stub") expect(entry.notes.startsWith("stub:")).toBe(true)
    }
  })

  test("every renderer call that looks like a bridge tag is classified", () => {
    const tiers = loadTiers()
    const unknown = extractRendererCalls().filter((t) => /^(App|Files|Storage|Drafts|Window|Menu|Plugin)[A-Z]/.test(t) && !(t in tiers))
    expect(unknown).toEqual([])
  })
})
