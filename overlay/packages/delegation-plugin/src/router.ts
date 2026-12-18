// Static rule-table task router (v1) behind an async routeTask(...) seam for future hybrid classifier fallback.

import {
  ROUTER_VERSION,
  type ModelRef,
  type RouteResult,
  type RoutingRule,
  type TaskRole,
} from "./contracts.js"

export interface RouterAgentInfo {
  readonly id: string
  readonly name: string
  readonly mode: "subagent" | "primary" | "all"
  readonly hidden?: boolean
  readonly model?: ModelRef
}

export interface RouterModelInfo {
  readonly id: string
  readonly providerID: string
  readonly type?: string
  readonly status?: "alpha" | "beta" | "deprecated" | "active"
  readonly enabled?: boolean
}

export interface RouteTaskInput {
  readonly task: string
  readonly role?: TaskRole
  readonly requestedAgent?: string
  readonly parentModel?: ModelRef
  readonly defaultModel?: ModelRef
  readonly agents: ReadonlyArray<RouterAgentInfo>
  readonly models: ReadonlyArray<RouterModelInfo>
  readonly rules: ReadonlyArray<RoutingRule>
}

export function isModelEligible(model: RouterModelInfo): boolean {
  if (model.enabled === false) return false
  if (model.status === "deprecated") return false
  if (model.type !== undefined && model.type !== "chat") return false
  return true
}

export function findEligibleModel(
  ref: ModelRef | undefined,
  models: ReadonlyArray<RouterModelInfo>,
): ModelRef | undefined {
  if (!ref) return undefined
  const found = models.find(
    (m) => m.providerID === ref.providerID && m.id === ref.id && isModelEligible(m),
  )
  if (!found) return undefined
  return ref.variant
    ? { providerID: found.providerID, id: found.id, variant: ref.variant }
    : { providerID: found.providerID, id: found.id }
}

export function resolveSubagent(
  requestedAgent: string | undefined,
  agents: ReadonlyArray<RouterAgentInfo>,
): RouterAgentInfo {
  if (requestedAgent) {
    const match = agents.find((a) => a.id === requestedAgent || a.name === requestedAgent)
    if (!match) throw new Error(`Unknown agent: ${requestedAgent}`)
    if (match.mode === "primary") throw new Error(`Agent "${requestedAgent}" cannot run as a subagent`)
    return match
  }
  const candidate =
    agents.find((a) => a.mode === "subagent" && !a.hidden) ??
    agents.find((a) => a.mode !== "primary" && !a.hidden) ??
    agents.find((a) => a.mode !== "primary")
  if (!candidate) throw new Error("No subagent-capable agent is available")
  return candidate
}

function ruleMatches(
  rule: RoutingRule,
  task: string,
  role: TaskRole | undefined,
  agent: RouterAgentInfo,
): boolean {
  if (rule.enabled === false) return false
  if (rule.role !== undefined && rule.role !== role) return false
  if (rule.agent !== undefined && rule.agent !== agent.id && rule.agent !== agent.name) return false
  if (rule.taskRegex !== undefined) {
    try {
      if (!new RegExp(rule.taskRegex, "i").test(task)) return false
    } catch {
      return false
    }
  }
  return true
}

/**
 * Resolves the target agent and model for a delegated task.
 * Kept async so v2 can plug in a hybrid classifier fallback without changing callers.
 */
export async function routeTask(input: RouteTaskInput): Promise<RouteResult> {
  const baseAgent = resolveSubagent(input.requestedAgent, input.agents)

  for (const rule of input.rules) {
    if (!ruleMatches(rule, input.task, input.role, baseAgent)) continue
    const eligible = findEligibleModel(rule.model, input.models)
    if (!eligible) continue

    let targetAgent = baseAgent
    if (!input.requestedAgent && rule.targetAgent) {
      const override = input.agents.find(
        (a) => (a.id === rule.targetAgent || a.name === rule.targetAgent) && a.mode !== "primary",
      )
      if (override) targetAgent = override
    }

    return {
      agent: targetAgent.id,
      model: eligible,
      reason: rule.reason ?? `Matched rule "${rule.id}"`,
      routerVersion: ROUTER_VERSION,
    }
  }

  const fallbackDefault = findEligibleModel(input.defaultModel, input.models)
  if (fallbackDefault) {
    return {
      agent: baseAgent.id,
      model: fallbackDefault,
      reason: "Fallback to configured default routing model",
      routerVersion: ROUTER_VERSION,
    }
  }

  const fallbackAgent = findEligibleModel(baseAgent.model, input.models)
  if (fallbackAgent) {
    return {
      agent: baseAgent.id,
      model: fallbackAgent,
      reason: `Fallback to agent "${baseAgent.id}" default model`,
      routerVersion: ROUTER_VERSION,
    }
  }

  const fallbackParent = findEligibleModel(input.parentModel, input.models)
  if (fallbackParent) {
    return {
      agent: baseAgent.id,
      model: fallbackParent,
      reason: "Fallback to parent session model",
      routerVersion: ROUTER_VERSION,
    }
  }

  const firstEligible = input.models.find(isModelEligible)
  if (firstEligible) {
    return {
      agent: baseAgent.id,
      model: { providerID: firstEligible.providerID, id: firstEligible.id },
      reason: "Fallback to first enabled chat model",
      routerVersion: ROUTER_VERSION,
    }
  }

  throw new Error("No enabled non-deprecated chat model is available for routing")
}
