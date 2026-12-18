// Pure task routing configuration model, storage helpers, and RPC definition for the OpenCode delegation plugin.

export interface ModelRef {
  readonly providerID: string
  readonly id: string
  readonly variant?: string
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

export const DELEGATION_RPC_ID = "rustycode.delegation"
export const STORAGE_STORE_NAME = "rustycode.routing"
export const STORAGE_CONFIG_KEY = "config"
export const LOCAL_FALLBACK_KEY = "rustycode.routing.config"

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
      ? Math.min(Math.floor(raw.defaultTimeoutMs), 45_000)
      : DEFAULT_ROUTING_CONFIG.defaultTimeoutMs
  return {
    mode,
    ...(defaultModel ? { defaultModel } : {}),
    rules,
    maxDepth,
    defaultTimeoutMs,
  }
}

export function formatModelLabel(model?: ModelRef): string {
  if (!model) return "None"
  return model.variant ? `${model.providerID}/${model.id}#${model.variant}` : `${model.providerID}/${model.id}`
}

export interface StorageTransport {
  read(name: string): Promise<Record<string, string>>
  write(name: string, key: string, value: string): Promise<void>
}

export async function loadLocalRoutingConfig(transport: StorageTransport): Promise<RoutingConfig> {
  const items = await transport.read(STORAGE_STORE_NAME)
  const raw = items[STORAGE_CONFIG_KEY]
  if (!raw) return { ...DEFAULT_ROUTING_CONFIG, rules: [] }
  try {
    return normalizeRoutingConfig(JSON.parse(raw))
  } catch {
    return { ...DEFAULT_ROUTING_CONFIG, rules: [] }
  }
}

export async function saveLocalRoutingConfig(
  config: RoutingConfig,
  transport: StorageTransport,
): Promise<RoutingConfig> {
  const normalized = normalizeRoutingConfig(config)
  await transport.write(STORAGE_STORE_NAME, STORAGE_CONFIG_KEY, JSON.stringify(normalized))
  return normalized
}

export function addRoutingRule(config: RoutingConfig, rule: RoutingRule): RoutingConfig {
  return normalizeRoutingConfig({
    ...config,
    rules: [...config.rules, rule],
  })
}

export function removeRoutingRule(config: RoutingConfig, id: string): RoutingConfig {
  return normalizeRoutingConfig({
    ...config,
    rules: config.rules.filter((r) => r.id !== id),
  })
}

export function toggleRoutingRule(config: RoutingConfig, id: string): RoutingConfig {
  return normalizeRoutingConfig({
    ...config,
    rules: config.rules.map((r) => (r.id === id ? { ...r, enabled: r.enabled === false } : r)),
  })
}
