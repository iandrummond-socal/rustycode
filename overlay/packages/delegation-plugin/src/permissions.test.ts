import { describe, expect, test } from "bun:test"
import {
  PermissionEscalationError,
  computeChildPermissions,
  evaluatePermissionRules,
} from "./permissions.js"

describe("computeChildPermissions", () => {
  test("parent allow does not override child agent deny (last-rule-wins safety)", () => {
    const childAgent = [
      { action: "read", resource: "*", effect: "allow" as const },
      { action: "shell", resource: "*", effect: "deny" as const },
    ]
    const childSession = computeChildPermissions({
      parentSessionPermissions: [{ action: "*", resource: "*", effect: "allow" }],
      childAgentPermissions: childAgent,
    })

    // OpenCode evaluates PermissionPolicy.fromRules(agent.permissions, session.permissions)
    const effective = [...childAgent, ...childSession]
    expect(evaluatePermissionRules(effective, "shell", "rm -rf /")).toBe("deny")
    expect(evaluatePermissionRules(effective, "read", "README.md")).toBe("allow")
  })

  test("parent deny cannot be bypassed by child agent allow", () => {
    const childAgent = [{ action: "execute", resource: "*", effect: "allow" as const }]
    const childSession = computeChildPermissions({
      parentSessionPermissions: [{ action: "execute", resource: "*", effect: "deny" }],
      childAgentPermissions: childAgent,
    })
    const effective = [...childAgent, ...childSession]
    expect(evaluatePermissionRules(effective, "execute", "anything")).toBe("deny")
  })

  test("requested narrowing rules are applied", () => {
    const childAgent = [{ action: "*", resource: "*", effect: "allow" as const }]
    const childSession = computeChildPermissions({
      parentSessionPermissions: [{ action: "*", resource: "*", effect: "allow" }],
      childAgentPermissions: childAgent,
      requestedPermissions: [
        { action: "write", resource: "*", effect: "deny" },
        { action: "shell", resource: "*", effect: "ask" },
      ],
    })
    const effective = [...childAgent, ...childSession]
    expect(evaluatePermissionRules(effective, "write", "src/a.ts")).toBe("deny")
    expect(evaluatePermissionRules(effective, "shell", "ls")).toBe("ask")
    expect(evaluatePermissionRules(effective, "read", "src/a.ts")).toBe("allow")
  })

  test("rejects escalation past parent deny or ask", () => {
    expect(() =>
      computeChildPermissions({
        parentSessionPermissions: [{ action: "shell", resource: "*", effect: "deny" }],
        requestedPermissions: [{ action: "shell", resource: "*", effect: "allow" }],
      }),
    ).toThrow(PermissionEscalationError)

    expect(() =>
      computeChildPermissions({
        parentSessionPermissions: [{ action: "shell", resource: "*", effect: "ask" }],
        requestedPermissions: [{ action: "shell", resource: "*", effect: "allow" }],
      }),
    ).toThrow(PermissionEscalationError)

    expect(() =>
      computeChildPermissions({
        parentSessionPermissions: [{ action: "shell", resource: "*", effect: "deny" }],
        requestedPermissions: [{ action: "shell", resource: "*", effect: "ask" }],
      }),
    ).toThrow(PermissionEscalationError)
  })

  test("rejects escalation past child agent deny or wildcard overlap", () => {
    expect(() =>
      computeChildPermissions({
        parentSessionPermissions: [{ action: "*", resource: "*", effect: "allow" }],
        childAgentPermissions: [{ action: "shell", resource: "rm*", effect: "deny" }],
        requestedPermissions: [{ action: "shell", resource: "*", effect: "allow" }],
      }),
    ).toThrow(PermissionEscalationError)
  })
})
