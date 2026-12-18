// Permission ceiling for delegated child sessions.
// OpenCode evaluates PermissionPolicy.fromRules(agent.permissions, session.permissions) using last-rule-wins.
// Passing parent permissions directly (or omitting permissions) would let parent allow rules override a stricter
// child agent deny/ask rule. This module enforces a monotonic ceiling: a child can only stay equal or narrow.

import type { PermissionEffect, PermissionRule } from "./contracts.js"

const STRICTNESS: Record<PermissionEffect, number> = {
  allow: 0,
  ask: 1,
  deny: 2,
}

export class PermissionEscalationError extends Error {
  readonly rule: PermissionRule
  readonly ceiling: PermissionEffect
  readonly source: "parent" | "child-agent"

  constructor(rule: PermissionRule, ceiling: PermissionEffect, source: "parent" | "child-agent") {
    super(
      `Permission escalation rejected: cannot grant "${rule.effect}" for ${rule.action}:${rule.resource} (ceiling is "${ceiling}" from ${source})`,
    )
    this.name = "PermissionEscalationError"
    this.rule = rule
    this.ceiling = ceiling
    this.source = source
  }
}

function wildcardMatch(pattern: string, value: string): boolean {
  if (pattern === "*") return true
  if (!pattern.includes("*")) return pattern === value
  const escaped = pattern.replace(/[.+?^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*")
  return new RegExp(`^${escaped}$`).test(value)
}

function patternsOverlap(a: string, b: string): boolean {
  return a === "*" || b === "*" || wildcardMatch(a, b) || wildcardMatch(b, a)
}

/** Evaluates a ruleset with OpenCode's last-rule-wins semantics. Defaults to "ask" when no rule matches. */
export function evaluatePermissionRules(
  rules: ReadonlyArray<PermissionRule>,
  action: string,
  resource: string,
  fallback: PermissionEffect = "ask",
): PermissionEffect {
  let effect: PermissionEffect = fallback
  for (const rule of rules) {
    if (wildcardMatch(rule.action, action) && wildcardMatch(rule.resource, resource)) {
      effect = rule.effect
    }
  }
  return effect
}

function findStricterCeiling(
  baseline: ReadonlyArray<PermissionRule>,
  requested: PermissionRule,
): PermissionEffect | undefined {
  const direct = evaluatePermissionRules(baseline, requested.action, requested.resource, "allow")
  let strictest: PermissionEffect | undefined =
    STRICTNESS[requested.effect] < STRICTNESS[direct] ? direct : undefined

  for (const rule of baseline) {
    if (STRICTNESS[rule.effect] <= STRICTNESS[requested.effect]) continue
    if (patternsOverlap(rule.action, requested.action) && patternsOverlap(rule.resource, requested.resource)) {
      const effectiveAtRule = evaluatePermissionRules(baseline, rule.action, rule.resource, "allow")
      if (STRICTNESS[effectiveAtRule] > STRICTNESS[requested.effect]) {
        if (!strictest || STRICTNESS[effectiveAtRule] > STRICTNESS[strictest]) {
          strictest = effectiveAtRule
        }
      }
    }
  }
  return strictest
}

export interface ComputeChildPermissionsInput {
  readonly parentAgentPermissions?: ReadonlyArray<PermissionRule>
  readonly parentSessionPermissions?: ReadonlyArray<PermissionRule>
  readonly childAgentPermissions?: ReadonlyArray<PermissionRule>
  readonly requestedPermissions?: ReadonlyArray<PermissionRule>
}

/**
 * Computes the explicit session.permissions ruleset for a delegated child session.
 */
export function computeChildPermissions(input: ComputeChildPermissionsInput): PermissionRule[] {
  const parentEffective: PermissionRule[] = [
    ...(input.parentAgentPermissions ?? []),
    ...(input.parentSessionPermissions ?? []),
  ]
  const childAgent = input.childAgentPermissions ?? []
  const requested = input.requestedPermissions ?? []

  for (const rule of requested) {
    const parentCeiling = findStricterCeiling(parentEffective, rule)
    if (parentCeiling) {
      throw new PermissionEscalationError(rule, parentCeiling, "parent")
    }
    const childCeiling = findStricterCeiling(childAgent, rule)
    if (childCeiling) {
      throw new PermissionEscalationError(rule, childCeiling, "child-agent")
    }
  }

  const out: PermissionRule[] = []

  // 1. Carry over parent session rules, dropping any parent allow rule that would weaken a stricter child agent rule.
  for (const rule of input.parentSessionPermissions ?? []) {
    if (rule.effect === "allow") {
      const childCeiling = findStricterCeiling(childAgent, rule)
      if (childCeiling) continue
    }
    out.push({ action: rule.action, resource: rule.resource, effect: rule.effect })
  }

  // 2. Append validated requested narrowing rules.
  for (const rule of requested) {
    out.push({ action: rule.action, resource: rule.resource, effect: rule.effect })
  }

  // 3. Re-assert child agent ask rules, then child agent deny rules so last-rule-wins cannot override them.
  for (const rule of childAgent) {
    if (rule.effect === "ask") {
      out.push({ action: rule.action, resource: rule.resource, effect: "ask" })
    }
  }
  for (const rule of childAgent) {
    if (rule.effect === "deny") {
      out.push({ action: rule.action, resource: rule.resource, effect: "deny" })
    }
  }

  // 4. Re-assert parent deny rules at the very end so nothing can bypass a parent deny.
  for (const rule of parentEffective) {
    if (rule.effect === "deny") {
      out.push({ action: rule.action, resource: rule.resource, effect: "deny" })
    }
  }

  // 5. Re-assert requested deny rules last so explicit caller narrowing always wins.
  for (const rule of requested) {
    if (rule.effect === "deny") {
      out.push({ action: rule.action, resource: rule.resource, effect: "deny" })
    }
  }

  return dedupeTrailing(out)
}

function dedupeTrailing(rules: PermissionRule[]): PermissionRule[] {
  const result: PermissionRule[] = []
  for (const rule of rules) {
    const prev = result[result.length - 1]
    if (prev && prev.action === rule.action && prev.resource === rule.resource && prev.effect === rule.effect) {
      continue
    }
    result.push(rule)
  }
  return result
}
