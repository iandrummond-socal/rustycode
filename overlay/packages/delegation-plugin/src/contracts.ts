// Shared contracts for RustyCode explicit delegation and optional automatic task routing.

export interface ModelRef {
  readonly providerID: string
  readonly id: string
  readonly variant?: string
}

export type PermissionEffect = "allow" | "deny" | "ask"

export interface PermissionRule {
  readonly action: string
  readonly resource: string
  readonly effect: PermissionEffect
}

export type TaskRole = "implementation" | "research" | "review" | "design" | "test" | "general"

export const TASK_ROLES: readonly TaskRole[] = [
  "implementation",
  "research",
  "review",
  "design",
  "test",
  "general",
]

export type RoutingMode = "auto" | "inherit" | "explicit"

export const ROUTING_MODES: readonly RoutingMode[] = ["auto", "inherit", "explicit"]

export type TargetSpec =
  | "auto"
  | "inherit"
  | {
      readonly agent?: string
      readonly model?: ModelRef
    }

export interface DelegateTaskInput {
  readonly task: string
  readonly role?: TaskRole
  readonly title?: string
  readonly target?: TargetSpec
  readonly mode?: "async" | "wait"
  readonly timeoutMs?: number
  readonly clientRequestId?: string
  readonly permissions?: ReadonlyArray<PermissionRule>
}

export interface RouteResult {
  readonly agent: string
  readonly model: ModelRef
  readonly reason: string
  readonly routerVersion: string
}

export interface SubagentMetadata {
  readonly role?: TaskRole
  readonly routingMode: RoutingMode
  readonly routingReason: string
  readonly routerVersion: string
  readonly delegatedBy: string
  readonly clientRequestId?: string
  readonly createdAt: number
}

export interface ReceiptRecord {
  readonly sessionID: string
  readonly parentSessionID: string
  readonly clientRequestId: string
  readonly agent: string
  readonly model: ModelRef
  readonly reason: string
  readonly routerVersion: string
  readonly createdAt: number
}

export interface DelegateTaskResult {
  readonly sessionID: string
  readonly status: "running" | "completed" | "timed_out"
  readonly agent: string
  readonly model: ModelRef
  readonly reason: string
  readonly routerVersion: string
  readonly replayed: boolean
  readonly summary?: string
}

export interface TaskCancelInput {
  readonly sessionID: string
}

export interface TaskCancelResult {
  readonly sessionID: string
  readonly cancelled: readonly string[]
  readonly alreadyIdle: readonly string[]
}

export interface RoutingRule {
  readonly id: string
  readonly enabled?: boolean
  readonly role?: TaskRole
  readonly agent?: string
  readonly taskRegex?: string
  readonly model: ModelRef
  readonly targetAgent?: string
  readonly reason?: string
}

export interface RoutingConfig {
  readonly mode: RoutingMode
  readonly defaultModel?: ModelRef
  readonly rules: readonly RoutingRule[]
  readonly maxDepth?: number
  readonly defaultTimeoutMs?: number
}

export const DEFAULT_ROUTING_CONFIG: RoutingConfig = {
  mode: "inherit",
  rules: [],
  maxDepth: 2,
  defaultTimeoutMs: 30_000,
}

export const DEFAULT_TIMEOUT_MS = 30_000
export const MAX_TIMEOUT_MS = 45_000
export const MAX_SUMMARY_BYTES = 16_384
export const DEFAULT_MAX_DEPTH = 2
export const ROUTER_VERSION = "static-v1"
export const DELEGATION_RPC_ID = "rustycode.delegation"
export const CONFIG_STORAGE_KEY = "config:routing"

export function formatModelString(model: ModelRef): string {
  const base = `${model.providerID}/${model.id}`
  return model.variant ? `${base}#${model.variant}` : base
}

export function parseModelString(raw: string): ModelRef | undefined {
  const trimmed = raw.trim()
  if (!trimmed) return undefined
  const slash = trimmed.indexOf("/")
  if (slash <= 0 || slash === trimmed.length - 1) return undefined
  const providerID = trimmed.slice(0, slash)
  const rest = trimmed.slice(slash + 1)
  const hash = rest.indexOf("#")
  if (hash < 0) return { providerID, id: rest }
  const id = rest.slice(0, hash)
  const variant = rest.slice(hash + 1)
  if (!id) return undefined
  return variant ? { providerID, id, variant } : { providerID, id }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

export function parseModelRef(value: unknown): ModelRef | undefined {
  if (!isRecord(value)) return undefined
  if (typeof value.providerID !== "string" || !value.providerID.trim()) return undefined
  if (typeof value.id !== "string" || !value.id.trim()) return undefined
  const variant = typeof value.variant === "string" && value.variant.trim() ? value.variant.trim() : undefined
  return variant
    ? { providerID: value.providerID.trim(), id: value.id.trim(), variant }
    : { providerID: value.providerID.trim(), id: value.id.trim() }
}

export function normalizeRoutingConfig(raw: unknown): RoutingConfig {
  if (!isRecord(raw)) return { ...DEFAULT_ROUTING_CONFIG, rules: [] }
  const mode: RoutingMode =
    raw.mode === "auto" || raw.mode === "inherit" || raw.mode === "explicit"
      ? raw.mode
      : DEFAULT_ROUTING_CONFIG.mode
  const defaultModel = parseModelRef(raw.defaultModel)
  const rules: RoutingRule[] = []
  if (Array.isArray(raw.rules)) {
    for (const item of raw.rules) {
      if (!isRecord(item)) continue
      const id = typeof item.id === "string" && item.id.trim() ? item.id.trim() : undefined
      const model = parseModelRef(item.model)
      if (!id || !model) continue
      const role =
        typeof item.role === "string" && (TASK_ROLES as readonly string[]).includes(item.role)
          ? (item.role as TaskRole)
          : undefined
      const agent = typeof item.agent === "string" && item.agent.trim() ? item.agent.trim() : undefined
      const taskRegex = typeof item.taskRegex === "string" && item.taskRegex.trim() ? item.taskRegex.trim() : undefined
      const targetAgent =
        typeof item.targetAgent === "string" && item.targetAgent.trim() ? item.targetAgent.trim() : undefined
      const reason = typeof item.reason === "string" && item.reason.trim() ? item.reason.trim() : undefined
      const enabled = typeof item.enabled === "boolean" ? item.enabled : true
      rules.push({
        id,
        enabled,
        ...(role ? { role } : {}),
        ...(agent ? { agent } : {}),
        ...(taskRegex ? { taskRegex } : {}),
        model,
        ...(targetAgent ? { targetAgent } : {}),
        ...(reason ? { reason } : {}),
      })
    }
  }
  const maxDepth =
    typeof raw.maxDepth === "number" && Number.isInteger(raw.maxDepth) && raw.maxDepth >= 1 && raw.maxDepth <= 8
      ? raw.maxDepth
      : DEFAULT_ROUTING_CONFIG.maxDepth
  const defaultTimeoutMs =
    typeof raw.defaultTimeoutMs === "number" && Number.isFinite(raw.defaultTimeoutMs) && raw.defaultTimeoutMs >= 100
      ? Math.min(Math.floor(raw.defaultTimeoutMs), MAX_TIMEOUT_MS)
      : DEFAULT_ROUTING_CONFIG.defaultTimeoutMs
  return {
    mode,
    ...(defaultModel ? { defaultModel } : {}),
    rules,
    maxDepth,
    defaultTimeoutMs,
  }
}

export const DELEGATION_RPC_DEFINITION = {
  id: DELEGATION_RPC_ID,
  methods: {
    getConfig: {
      input: { type: "object", properties: {} },
      output: { type: "object" },
    },
    setConfig: {
      input: { type: "object" },
      output: { type: "object" },
    },
  },
  events: {},
} as const
