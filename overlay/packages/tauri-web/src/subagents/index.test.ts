import { describe, expect, test } from "bun:test"
import { formatSubagentModelPill, formatSubagentTooltip } from "./format"

describe("subagents formatting", () => {
  test("formats model pill with and without variant", () => {
    expect(formatSubagentModelPill(undefined)).toBeUndefined()
    expect(formatSubagentModelPill({ id: "gpt-5-mini" })).toBe("gpt-5-mini")
    expect(formatSubagentModelPill({ providerID: "openai", id: "gpt-5", variant: "high" })).toBe("gpt-5#high")
  })

  test("formats tooltip with title, model, and routingReason", () => {
    expect(formatSubagentTooltip({ id: "ses_1" })).toBe("Sub-agent")
    expect(
      formatSubagentTooltip({
        id: "ses_2",
        title: "Security audit",
        model: { providerID: "openai", id: "gpt-5", variant: "high" },
        metadata: { subagent: { routingReason: 'Matched rule "review-sec"' } },
      }),
    ).toBe('Security audit — Model: openai/gpt-5#high — Routing: Matched rule "review-sec"')
  })
})
