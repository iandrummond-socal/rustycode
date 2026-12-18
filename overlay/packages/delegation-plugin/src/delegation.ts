// Explicit task delegation (delegate_task) and recursive descendant cancellation (task_cancel).

import { createHash, randomUUID } from "node:crypto"
import {
  DEFAULT_MAX_DEPTH,
  DEFAULT_TIMEOUT_MS,
  MAX_SUMMARY_BYTES,
  MAX_TIMEOUT_MS,
  ROUTER_VERSION,
  formatModelString,
  normalizeRoutingConfig,
  type DelegateTaskInput,
  type DelegateTaskResult,
  type ModelRef,
  type PermissionRule,
  type ReceiptRecord,
  type RoutingConfig,
  type RoutingMode,
  type SubagentMetadata,
  type TaskCancelInput,
  type TaskCancelResult,
} from "./contracts.js"
import { computeChildPermissions } from "./permissions.js"
import { findEligibleModel, resolveSubagent, routeTask, type RouterAgentInfo, type RouterModelInfo } from "./router.js"

export interface SessionRecord {
  readonly id: string
  readonly parentID?: string
  readonly title?: string
  readonly agent?: string
  readonly model?: ModelRef
  readonly time?: { readonly archived?: number }
  readonly permissions?: ReadonlyArray<PermissionRule>
  readonly metadata?: Readonly<Record<string, unknown>>
}

export interface AgentRecord extends RouterAgentInfo {
  readonly permissions?: ReadonlyArray<PermissionRule>
}

export interface DelegationDeps {
  readonly session: {
    get(input: { sessionID: string }): Promise<SessionRecord | undefined>
    list(input: {
      parentID?: string
      cursor?: string
      limit?: number
    }): Promise<{ data: ReadonlyArray<SessionRecord>; cursor?: { next?: string | null } }>
    create(input: {
      id?: string
      parentID?: string
      title?: string
      agent?: string
      model?: ModelRef
      metadata?: Record<string, unknown>
      permissions?: ReadonlyArray<PermissionRule>
    }): Promise<SessionRecord>
    prompt(input: { sessionID: string; text: string }): Promise<unknown>
    wait(input: { sessionID: string }): Promise<void>
    context(input: { sessionID: string }): Promise<ReadonlyArray<Record<string, unknown>>>
    interrupt(input: { sessionID: string }): Promise<{ interrupted: boolean }>
  }
  readonly agent: {
    list(): Promise<{ data: ReadonlyArray<AgentRecord> }>
  }
  readonly model: {
    list(): Promise<{ data: ReadonlyArray<RouterModelInfo> }>
  }
  readonly storage: {
    get(key: string): Promise<unknown>
    set(key: string, value: unknown): Promise<void>
  }
  readonly getConfig: () => Promise<RoutingConfig>
  readonly now?: () => number
  readonly route?: typeof routeTask
}

export function receiptStorageKey(parentSessionID: string, clientRequestId: string): string {
  return `receipt:${parentSessionID}:${clientRequestId}`
}

export function deterministicSessionID(parentSessionID: string, clientRequestId?: string): string {
  if (clientRequestId) {
    const digest = createHash("sha256").update(`${parentSessionID}:${clientRequestId}`).digest("hex").slice(0, 24)
    return `ses_del_${digest}`
  }
  return `ses_del_${randomUUID().replace(/-/g, "").slice(0, 24)}`
}

export function clampTimeoutMs(requested?: number, defaultMs = DEFAULT_TIMEOUT_MS): number {
  const base = requested !== undefined && Number.isFinite(requested) ? requested : defaultMs
  return Math.min(Math.max(Math.floor(base), 100), MAX_TIMEOUT_MS)
}

export function truncateUtf8(text: string, maxBytes = MAX_SUMMARY_BYTES): string {
  const encoder = new TextEncoder()
  const bytes = encoder.encode(text)
  if (bytes.length <= maxBytes) return text
  const suffix = "\n...[truncated]"
  const suffixBytes = encoder.encode(suffix).length
  const target = Math.max(0, maxBytes - suffixBytes)
  let end = target
  // Avoid splitting a multi-byte UTF-8 sequence.
  while (end > 0 && (bytes[end] & 0xc0) === 0x80) end--
  return new TextDecoder().decode(bytes.subarray(0, end)) + suffix
}

export function extractAssistantSummary(messages: ReadonlyArray<Record<string, unknown>>): string | undefined {
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i]
    if (!msg || msg.type !== "assistant") continue
    const chunks: string[] = []
    if (typeof msg.content === "string" && msg.content.trim()) {
      chunks.push(msg.content)
    } else if (Array.isArray(msg.content)) {
      for (const part of msg.content) {
        if (part && typeof part === "object" && (part as { type?: unknown }).type === "text") {
          const text = (part as { text?: unknown }).text
          if (typeof text === "string" && text.trim()) chunks.push(text)
        }
      }
    } else if (Array.isArray(msg.parts)) {
      for (const part of msg.parts) {
        if (part && typeof part === "object" && (part as { type?: unknown }).type === "text") {
          const text = (part as { text?: unknown }).text
          if (typeof text === "string" && text.trim()) chunks.push(text)
        }
      }
    }
    if (chunks.length > 0) {
      return truncateUtf8(chunks.join("\n").trim(), MAX_SUMMARY_BYTES)
    }
  }
  return undefined
}

async function measureDepth(parent: SessionRecord, deps: DelegationDeps, maxDepth: number): Promise<number> {
  let depth = 0
  let current: SessionRecord | undefined = parent
  const visited = new Set<string>([parent.id])
  while (current?.parentID) {
    depth += 1
    if (depth >= maxDepth) return depth
    if (visited.has(current.parentID)) return depth
    visited.add(current.parentID)
    current = await deps.session.get({ sessionID: current.parentID })
  }
  return depth
}

function isReceiptRecord(value: unknown): value is ReceiptRecord {
  if (!value || typeof value !== "object") return false
  const v = value as Record<string, unknown>
  return (
    typeof v.sessionID === "string" &&
    typeof v.parentSessionID === "string" &&
    typeof v.clientRequestId === "string" &&
    typeof v.agent === "string" &&
    typeof v.reason === "string" &&
    typeof v.routerVersion === "string" &&
    typeof v.model === "object" &&
    v.model !== null
  )
}

export async function executeDelegateTask(
  input: DelegateTaskInput,
  parentSessionID: string,
  deps: DelegationDeps,
): Promise<DelegateTaskResult> {
  if (!parentSessionID) throw new Error("delegate_task requires an active parent sessionID")
  if (!input.task || !input.task.trim()) throw new Error("delegate_task requires a non-empty task")

  const parent = await deps.session.get({ sessionID: parentSessionID })
  if (!parent) throw new Error(`Parent session not found: ${parentSessionID}`)
  if (parent.time?.archived !== undefined) {
    throw new Error(`Parent session ${parentSessionID} is archived and cannot delegate tasks`)
  }

  const config = normalizeRoutingConfig(await deps.getConfig())
  const maxDepth = config.maxDepth ?? DEFAULT_MAX_DEPTH
  const depth = await measureDepth(parent, deps, maxDepth)
  if (depth >= maxDepth) {
    throw new Error(`Delegation depth limit reached (${maxDepth})`)
  }

  // Check idempotency receipt BEFORE routing so retries replay the original resolved target without re-routing.
  if (input.clientRequestId) {
    const existing = await deps.storage.get(receiptStorageKey(parentSessionID, input.clientRequestId))
    if (isReceiptRecord(existing)) {
      return {
        sessionID: existing.sessionID,
        status: "running",
        agent: existing.agent,
        model: existing.model,
        reason: existing.reason,
        routerVersion: existing.routerVersion,
        replayed: true,
      }
    }
  }

  const [{ data: agents }, { data: models }] = await Promise.all([deps.agent.list(), deps.model.list()])
  const routerFn = deps.route ?? routeTask

  let resolvedAgent: string
  let resolvedModel: ModelRef
  let reason: string
  let routerVersion = ROUTER_VERSION
  let routingMode: RoutingMode

  if (typeof input.target === "object" && input.target !== null) {
    routingMode = "explicit"
    const targetAgent = resolveSubagent(input.target.agent, agents)
    resolvedAgent = targetAgent.id
    if (input.target.model) {
      const eligible = findEligibleModel(input.target.model, models)
      if (!eligible) {
        throw new Error(`Requested model is unavailable or deprecated: ${formatModelString(input.target.model)}`)
      }
      resolvedModel = eligible
      reason = `Explicit target model ${formatModelString(eligible)}`
    } else {
      const fallback = findEligibleModel(targetAgent.model, models) ?? findEligibleModel(parent.model, models)
      if (!fallback) throw new Error("No eligible model available for explicit delegation target")
      resolvedModel = fallback
      reason = targetAgent.model ? `Explicit agent "${targetAgent.id}" default model` : "Inherited parent model"
    }
  } else {
    const effectiveMode: RoutingMode =
      input.target === "auto" || input.target === "inherit" ? input.target : config.mode

    routingMode = effectiveMode

    if (effectiveMode === "inherit") {
      const targetAgent = resolveSubagent(undefined, agents)
      resolvedAgent = targetAgent.id
      const inherited =
        findEligibleModel(parent.model, models) ?? findEligibleModel(targetAgent.model, models)
      if (!inherited) throw new Error("Parent session has no eligible model to inherit")
      resolvedModel = inherited
      reason = "Inherited parent session model"
    } else if (effectiveMode === "explicit" && config.defaultModel) {
      const targetAgent = resolveSubagent(undefined, agents)
      resolvedAgent = targetAgent.id
      const explicitModel =
        findEligibleModel(config.defaultModel, models) ?? findEligibleModel(parent.model, models)
      if (!explicitModel) throw new Error("Configured explicit default model is unavailable")
      resolvedModel = explicitModel
      reason = `Configured explicit model ${formatModelString(explicitModel)}`
    } else {
      const routed = await routerFn({
        task: input.task,
        role: input.role,
        parentModel: parent.model,
        defaultModel: config.defaultModel,
        agents,
        models,
        rules: config.rules,
      })
      resolvedAgent = routed.agent
      resolvedModel = routed.model
      reason = routed.reason
      routerVersion = routed.routerVersion
    }
  }

  const parentAgentRecord = parent.agent ? agents.find((a) => a.id === parent.agent || a.name === parent.agent) : undefined
  const childAgentRecord = agents.find((a) => a.id === resolvedAgent)
  const childPermissions = computeChildPermissions({
    parentAgentPermissions: parentAgentRecord?.permissions,
    parentSessionPermissions: parent.permissions,
    childAgentPermissions: childAgentRecord?.permissions,
    requestedPermissions: input.permissions,
  })

  const createdAt = (deps.now ?? Date.now)()
  const sessionID = deterministicSessionID(parentSessionID, input.clientRequestId)
  const title = input.title?.trim() || input.task.trim().slice(0, 80)

  const subagentMeta: SubagentMetadata = {
    ...(input.role ? { role: input.role } : {}),
    routingMode,
    routingReason: reason,
    routerVersion,
    delegatedBy: parentSessionID,
    ...(input.clientRequestId ? { clientRequestId: input.clientRequestId } : {}),
    createdAt,
  }

  const child = await deps.session.create({
    id: sessionID,
    parentID: parentSessionID,
    title,
    agent: resolvedAgent,
    model: resolvedModel,
    metadata: { subagent: subagentMeta },
    permissions: childPermissions,
  })

  if (input.clientRequestId) {
    const receipt: ReceiptRecord = {
      sessionID: child.id,
      parentSessionID,
      clientRequestId: input.clientRequestId,
      agent: resolvedAgent,
      model: resolvedModel,
      reason,
      routerVersion,
      createdAt,
    }
    await deps.storage.set(receiptStorageKey(parentSessionID, input.clientRequestId), receipt)
  }

  const promptText = [
    "You are a delegated subagent spawned by another session.",
    input.role ? `Assigned role: ${input.role}` : "",
    input.task,
  ]
    .filter(Boolean)
    .join("\n")

  await deps.session.prompt({
    sessionID: child.id,
    text: promptText,
  })

  if (input.mode === "wait") {
    const timeoutMs = clampTimeoutMs(input.timeoutMs, config.defaultTimeoutMs ?? DEFAULT_TIMEOUT_MS)
    let timer: ReturnType<typeof setTimeout> | undefined
    const outcome = await Promise.race<"completed" | "timed_out">([
      deps.session.wait({ sessionID: child.id }).then(() => "completed" as const),
      new Promise<"timed_out">((resolve) => {
        timer = setTimeout(() => resolve("timed_out"), timeoutMs)
      }),
    ])
    if (timer !== undefined) clearTimeout(timer)

    if (outcome === "timed_out") {
      // NEVER cancel on timeout: OpenCode's native background reporting delivers completion asynchronously.
      return {
        sessionID: child.id,
        status: "timed_out",
        agent: resolvedAgent,
        model: resolvedModel,
        reason,
        routerVersion,
        replayed: false,
      }
    }

    const messages = await deps.session.context({ sessionID: child.id })
    const summary = extractAssistantSummary(messages)
    return {
      sessionID: child.id,
      status: "completed",
      agent: resolvedAgent,
      model: resolvedModel,
      reason,
      routerVersion,
      replayed: false,
      ...(summary ? { summary } : {}),
    }
  }

  return {
    sessionID: child.id,
    status: "running",
    agent: resolvedAgent,
    model: resolvedModel,
    reason,
    routerVersion,
    replayed: false,
  }
}

async function listDirectChildren(parentID: string, deps: DelegationDeps): Promise<SessionRecord[]> {
  const children: SessionRecord[] = []
  let cursor: string | undefined
  for (let page = 0; page < 50; page++) {
    const res = await deps.session.list({ parentID, ...(cursor ? { cursor } : {}) })
    children.push(...res.data)
    const next = res.cursor?.next
    if (!next) break
    cursor = next
  }
  return children
}

async function verifyDescendant(
  targetSessionID: string,
  ancestorSessionID: string,
  deps: DelegationDeps,
): Promise<void> {
  if (targetSessionID === ancestorSessionID) {
    throw new Error("task_cancel cannot cancel the calling session itself; pass a descendant sessionID")
  }
  let current = await deps.session.get({ sessionID: targetSessionID })
  if (!current) throw new Error(`Session not found: ${targetSessionID}`)
  const visited = new Set<string>([targetSessionID])
  while (current?.parentID) {
    if (current.parentID === ancestorSessionID) return
    if (visited.has(current.parentID)) break
    visited.add(current.parentID)
    current = await deps.session.get({ sessionID: current.parentID })
  }
  throw new Error(`Session ${targetSessionID} is not a descendant of ${ancestorSessionID}`)
}

export async function executeTaskCancel(
  input: TaskCancelInput,
  callerSessionID: string,
  deps: DelegationDeps,
): Promise<TaskCancelResult> {
  if (!callerSessionID) throw new Error("task_cancel requires an active caller sessionID")
  if (!input.sessionID || !input.sessionID.trim()) throw new Error("task_cancel requires a sessionID")

  await verifyDescendant(input.sessionID, callerSessionID, deps)

  // Collect descendants post-order (deepest children first, target session last).
  const postOrder: string[] = []
  const visited = new Set<string>()
  const walk = async (id: string) => {
    if (visited.has(id)) return
    visited.add(id)
    const kids = await listDirectChildren(id, deps)
    for (const kid of kids) {
      await walk(kid.id)
    }
    postOrder.push(id)
  }
  await walk(input.sessionID)

  const cancelled: string[] = []
  const alreadyIdle: string[] = []
  for (const id of postOrder) {
    const res = await deps.session.interrupt({ sessionID: id })
    if (res.interrupted) cancelled.push(id)
    else alreadyIdle.push(id)
  }

  return {
    sessionID: input.sessionID,
    cancelled,
    alreadyIdle,
  }
}

export const DELEGATE_TASK_INPUT_SCHEMA = {
  type: "object",
  required: ["task"],
  properties: {
    task: { type: "string", description: "The task instructions for the delegated child session." },
    role: {
      type: "string",
      enum: ["implementation", "research", "review", "design", "test", "general"],
      description: "Optional task role used by the task router.",
    },
    title: { type: "string", description: "Short display title for the child session." },
    target: {
      description: 'Routing target: "auto", "inherit", or { agent?, model?: { providerID, id, variant? } }.',
      oneOf: [
        { type: "string", enum: ["auto", "inherit"] },
        {
          type: "object",
          properties: {
            agent: { type: "string" },
            model: {
              type: "object",
              required: ["providerID", "id"],
              properties: {
                providerID: { type: "string" },
                id: { type: "string" },
                variant: { type: "string" },
              },
            },
          },
        },
      ],
    },
    mode: {
      type: "string",
      enum: ["async", "wait"],
      description: 'Execution mode: "async" (default) returns immediately; "wait" waits up to timeoutMs (<=45s) without cancelling on timeout.',
    },
    timeoutMs: {
      type: "number",
      description: "Wait timeout in milliseconds when mode is wait (default 30000, hard cap 45000).",
    },
    clientRequestId: {
      type: "string",
      description: "Optional idempotency key; retries with the same key replay the original child session without re-routing.",
    },
    permissions: {
      type: "array",
      description: "Optional permission narrowing rules for the child session. Escalations are rejected.",
      items: {
        type: "object",
        required: ["action", "resource", "effect"],
        properties: {
          action: { type: "string" },
          resource: { type: "string" },
          effect: { type: "string", enum: ["allow", "deny", "ask"] },
        },
      },
    },
  },
} as const

export const TASK_CANCEL_INPUT_SCHEMA = {
  type: "object",
  required: ["sessionID"],
  properties: {
    sessionID: {
      type: "string",
      description: "The descendant sessionID to cancel recursively (post-order).",
    },
  },
} as const
