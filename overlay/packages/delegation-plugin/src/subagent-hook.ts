// tool.hook("execute.before") on OpenCode's built-in "subagent" tool.
// When auto-routing is enabled (mode === "auto") and event.input.model is omitted,
// runs routeTask and sets event.input.model to "providerID/modelID" or "providerID/modelID#variant".

import { formatModelString, normalizeRoutingConfig, type RoutingConfig } from "./contracts.js"
import { routeTask, type RouterAgentInfo, type RouterModelInfo } from "./router.js"

export interface SubagentHookDeps {
  readonly session: {
    get(input: { sessionID: string }): Promise<{ model?: { providerID: string; id: string; variant?: string } } | undefined>
  }
  readonly agent: {
    list(): Promise<{ data: ReadonlyArray<RouterAgentInfo> }>
  }
  readonly model: {
    list(): Promise<{ data: ReadonlyArray<RouterModelInfo> }>
  }
  readonly getConfig: () => Promise<RoutingConfig>
  readonly route?: typeof routeTask
}

export interface ExecuteBeforeEvent {
  tool: string
  readonly sessionID: string
  input: unknown
}

export function createSubagentBeforeHook(deps: SubagentHookDeps) {
  return async (event: ExecuteBeforeEvent): Promise<void> => {
    if (event.tool !== "subagent") return
    if (!event.input || typeof event.input !== "object" || Array.isArray(event.input)) return

    const input = event.input as Record<string, unknown>
    // Respect explicit model overrides; only auto-route when model is omitted or blank.
    if (typeof input.model === "string" && input.model.trim().length > 0) return

    const config = normalizeRoutingConfig(await deps.getConfig())
    if (config.mode !== "auto") return

    const [parent, { data: agents }, { data: models }] = await Promise.all([
      deps.session.get({ sessionID: event.sessionID }),
      deps.agent.list(),
      deps.model.list(),
    ])

    const prompt = typeof input.prompt === "string" ? input.prompt : ""
    const description = typeof input.description === "string" ? input.description : ""
    const requestedAgent = typeof input.agent === "string" && input.agent.trim() ? input.agent.trim() : undefined

    const routerFn = deps.route ?? routeTask
    const routed = await routerFn({
      task: prompt || description,
      requestedAgent,
      parentModel: parent?.model,
      defaultModel: config.defaultModel,
      agents,
      models,
      rules: config.rules,
    })

    event.input = {
      ...input,
      model: formatModelString(routed.model),
    }
  }
}
