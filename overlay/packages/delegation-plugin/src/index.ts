// OpenCode v2.4.4 Promise plugin entrypoint for RustyCode explicit delegation and optional automatic task routing.

import {
  CONFIG_STORAGE_KEY,
  DELEGATION_RPC_DEFINITION,
  DELEGATION_RPC_ID,
  formatModelString,
  normalizeRoutingConfig,
  type DelegateTaskInput,
  type RoutingConfig,
  type TaskCancelInput,
} from "./contracts.js"
import {
  DELEGATE_TASK_INPUT_SCHEMA,
  TASK_CANCEL_INPUT_SCHEMA,
  executeDelegateTask,
  executeTaskCancel,
  type DelegationDeps,
} from "./delegation.js"
import { createSubagentBeforeHook, type ExecuteBeforeEvent } from "./subagent-hook.js"

export * from "./contracts.js"
export * from "./permissions.js"
export * from "./router.js"
export * from "./delegation.js"
export * from "./subagent-hook.js"

// Minimal structural type matching @opencode/plugin/promise Context so this package has zero runtime deps.
export interface PluginContext {
  readonly options?: Record<string, unknown>
  readonly storage: {
    get(key: string): Promise<unknown>
    set(key: string, value: unknown): Promise<void>
  }
  readonly session: DelegationDeps["session"]
  readonly agent: DelegationDeps["agent"]
  readonly model: DelegationDeps["model"]
  readonly tool: {
    transform(
      callback: (editor: {
        add(tool: {
          name: string
          description: string
          input: Record<string, unknown>
          execute: (
            input: unknown,
            context: { sessionID: string },
          ) => Promise<{ output: unknown; content: string; metadata?: Record<string, unknown> }>
        }): void
      }) => void,
    ): Promise<unknown>
    hook(name: "execute.before", callback: (event: ExecuteBeforeEvent) => Promise<void> | void): Promise<unknown>
  }
  readonly rpc?: {
    register(
      definition: typeof DELEGATION_RPC_DEFINITION,
      handlers: {
        getConfig: () => Promise<RoutingConfig>
        setConfig: (input: unknown) => Promise<RoutingConfig>
      },
    ): Promise<unknown>
  }
}

export async function setupDelegationPlugin(ctx: PluginContext): Promise<void> {
  const getConfig = async (): Promise<RoutingConfig> => {
    const stored = await ctx.storage.get(CONFIG_STORAGE_KEY)
    if (stored !== undefined) return normalizeRoutingConfig(stored)
    return normalizeRoutingConfig(ctx.options)
  }

  const setConfig = async (raw: unknown): Promise<RoutingConfig> => {
    const next = normalizeRoutingConfig(raw)
    await ctx.storage.set(CONFIG_STORAGE_KEY, next)
    return next
  }

  const deps: DelegationDeps = {
    session: ctx.session,
    agent: ctx.agent,
    model: ctx.model,
    storage: ctx.storage,
    getConfig,
  }

  if (ctx.rpc) {
    await ctx.rpc.register(DELEGATION_RPC_DEFINITION, {
      getConfig: async () => getConfig(),
      setConfig: async (input) => setConfig(input),
    })
  }

  await ctx.tool.transform((editor) => {
    editor.add({
      name: "delegate_task",
      description: [
        "Delegate a task to a child session with explicit or automatic model routing and narrowed permissions.",
        'Supports mode: "async" (returns immediately) or "wait" (waits up to 45s without cancelling on timeout).',
        "Pass clientRequestId for idempotent retries that replay the original child session without re-routing.",
      ].join(" "),
      input: DELEGATE_TASK_INPUT_SCHEMA as unknown as Record<string, unknown>,
      execute: async (rawInput, toolCtx) => {
        const result = await executeDelegateTask(rawInput as DelegateTaskInput, toolCtx.sessionID, deps)
        const modelStr = formatModelString(result.model)
        const lines = [
          `Delegated task (${result.status}${result.replayed ? ", replayed" : ""}): sessionID=${result.sessionID}`,
          `Agent: ${result.agent} | Model: ${modelStr} | Reason: ${result.reason}`,
          ...(result.summary ? ["", result.summary] : []),
        ]
        return {
          output: result,
          content: lines.join("\n"),
          metadata: {
            sessionID: result.sessionID,
            status: result.status,
            agent: result.agent,
            model: modelStr,
            replayed: result.replayed,
          },
        }
      },
    })

    editor.add({
      name: "task_cancel",
      description:
        "Recursively cancel a delegated descendant session and all of its nested child sessions in post-order.",
      input: TASK_CANCEL_INPUT_SCHEMA as unknown as Record<string, unknown>,
      execute: async (rawInput, toolCtx) => {
        const result = await executeTaskCancel(rawInput as TaskCancelInput, toolCtx.sessionID, deps)
        return {
          output: result,
          content: `Cancelled ${result.cancelled.length} session(s); ${result.alreadyIdle.length} already idle.`,
          metadata: {
            sessionID: result.sessionID,
            cancelled: result.cancelled,
            alreadyIdle: result.alreadyIdle,
          },
        }
      },
    })
  })

  await ctx.tool.hook("execute.before", createSubagentBeforeHook(deps))
}

export default {
  id: DELEGATION_RPC_ID,
  setup: setupDelegationPlugin,
}
