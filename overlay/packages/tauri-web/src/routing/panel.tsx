// Task routing control panel for the Context pane (a RustyCode addition).
// Provides a 3-way mode toggle (Auto | Inherit | Explicit), default model/variant picker, and static rule editor,
// reusing the provider/model catalog pattern from src/tokens/handoff.tsx and syncing live with the server plugin via RPC.

import { createEffect, createMemo, createSignal, For, Show } from "solid-js"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@opencode/ui/button"
import type { ModelInfo, ProviderInfo } from "@opencode/client/promise"
import type { MountedSession } from "@opencode/plugin/gui"
import {
  DEFAULT_ROUTING_CONFIG,
  DELEGATION_RPC_DEFINITION,
  LOCAL_FALLBACK_KEY,
  ROUTING_MODES,
  STORAGE_CONFIG_KEY,
  TASK_ROLES,
  addRoutingRule,
  formatModelLabel,
  loadLocalRoutingConfig,
  normalizeRoutingConfig,
  removeRoutingRule,
  saveLocalRoutingConfig,
  toggleRoutingRule,
  type ModelRef,
  type RoutingConfig,
  type RoutingMode,
  type StorageTransport,
  type TaskRole,
} from "./config"

type Props = {
  session: MountedSession
}

type RpcSyncState = "loading" | "synced" | "local-only"

const MODE_LABELS: Record<RoutingMode, string> = {
  auto: "Auto",
  inherit: "Inherit",
  explicit: "Explicit",
}

const modelKey = (model: { providerID: string; id: string }) => `${model.providerID}\n${model.id}`

const tauriStorageTransport: StorageTransport = {
  async read(name) {
    try {
      const res = await invoke<{ items?: Record<string, string> }>("desktop_rpc", {
        tag: "StorageItems",
        payload: { name },
      })
      if (res && typeof res === "object" && res.items && typeof res.items === "object") return res.items
    } catch {
      // Fall back to localStorage outside Tauri.
    }
    try {
      const raw = globalThis.localStorage?.getItem(LOCAL_FALLBACK_KEY)
      return raw ? { [STORAGE_CONFIG_KEY]: raw } : {}
    } catch {
      return {}
    }
  },
  async write(name, key, value) {
    try {
      await invoke("desktop_rpc", {
        tag: "StorageUpdate",
        payload: { name, insert: { [key]: value }, remove: [] },
      })
    } catch {
      // Fall back to localStorage.
    }
    try {
      globalThis.localStorage?.setItem(LOCAL_FALLBACK_KEY, value)
    } catch {
      // Ignore storage failures.
    }
  },
}

export function TaskRoutingPanel(props: Props) {
  const [open, setOpen] = createSignal(false)
  const [config, setConfig] = createSignal<RoutingConfig>(DEFAULT_ROUTING_CONFIG)
  const [syncState, setSyncState] = createSignal<RpcSyncState>("loading")
  const [syncError, setSyncError] = createSignal<string>()

  // New-rule draft state
  const [ruleRole, setRuleRole] = createSignal<TaskRole | "">("review")
  const [ruleRegex, setRuleRegex] = createSignal("")
  const [ruleModelKey, setRuleModelKey] = createSignal("")
  const [ruleVariant, setRuleVariant] = createSignal("")

  const location = () => props.session.location
  const data = () => props.session.server.data

  // Reuse the same catalog sync pattern as src/tokens/handoff.tsx.
  createEffect(() => {
    const loc = location()
    if (!loc || !props.session.server.connected) return
    void data().location.provider.sync(loc)
    void data().location.model.sync(loc)
  })

  const providers = createMemo<ReadonlyArray<ProviderInfo>>(() => {
    const loc = location()
    if (!loc) return []
    return data().location.provider.list(loc) ?? []
  })

  const models = createMemo<ReadonlyArray<ModelInfo>>(() => {
    const loc = location()
    if (!loc) return []
    return (data().location.model.list(loc) ?? []).filter(
      (m) => m.enabled && m.status !== "deprecated" && (!m.type || m.type === "chat"),
    )
  })

  const modelByKey = createMemo(() => {
    const map = new Map<string, ModelInfo>()
    for (const m of models()) map.set(modelKey(m), m)
    return map
  })

  const providerName = (id: string) => providers().find((p) => p.id === id)?.name ?? id

  const rpcClient = () => {
    if (!props.session.server.connected) return undefined
    try {
      return props.session.server.client.rpc(DELEGATION_RPC_DEFINITION)
    } catch {
      return undefined
    }
  }

  // Initial load: local storage immediately, then live plugin RPC if loaded.
  createEffect(() => {
    const connected = props.session.server.connected
    void (async () => {
      const local = await loadLocalRoutingConfig(tauriStorageTransport)
      setConfig(local)
      if (!connected) {
        setSyncState("local-only")
        return
      }
      const rpc = rpcClient()
      if (!rpc) {
        setSyncState("local-only")
        return
      }
      try {
        const remote = normalizeRoutingConfig(await rpc.getConfig({}))
        setConfig(remote)
        await saveLocalRoutingConfig(remote, tauriStorageTransport)
        setSyncState("synced")
        setSyncError(undefined)
      } catch {
        setSyncState("local-only")
      }
    })()
  })

  const commit = async (next: RoutingConfig) => {
    const normalized = await saveLocalRoutingConfig(next, tauriStorageTransport)
    setConfig(normalized)
    setSyncError(undefined)
    const rpc = rpcClient()
    if (!rpc) {
      setSyncState("local-only")
      return
    }
    try {
      const saved = normalizeRoutingConfig(await rpc.setConfig(normalized))
      setConfig(saved)
      await saveLocalRoutingConfig(saved, tauriStorageTransport)
      setSyncState("synced")
    } catch (err) {
      setSyncState("local-only")
      setSyncError(err instanceof Error ? err.message : String(err))
    }
  }

  const setMode = (mode: RoutingMode) => void commit({ ...config(), mode })

  const setDefaultModelFromKey = (key: string, variant?: string) => {
    if (!key) {
      const { defaultModel: _drop, ...rest } = config()
      void commit(rest)
      return
    }
    const found = modelByKey().get(key)
    if (!found) return
    const trimmedVariant = variant?.trim()
    const nextModel: ModelRef = trimmedVariant
      ? { providerID: found.providerID, id: found.id, variant: trimmedVariant }
      : { providerID: found.providerID, id: found.id }
    void commit({ ...config(), defaultModel: nextModel })
  }

  const addRule = () => {
    const found = modelByKey().get(ruleModelKey()) ?? models()[0]
    if (!found) return
    const trimmedVariant = ruleVariant().trim()
    const model: ModelRef = trimmedVariant
      ? { providerID: found.providerID, id: found.id, variant: trimmedVariant }
      : { providerID: found.providerID, id: found.id }
    const role = ruleRole() || undefined
    const taskRegex = ruleRegex().trim() || undefined
    const id = `rule-${Date.now().toString(36)}`
    void commit(
      addRoutingRule(config(), {
        id,
        enabled: true,
        ...(role ? { role } : {}),
        ...(taskRegex ? { taskRegex } : {}),
        model,
      }),
    )
    setRuleRegex("")
    setRuleVariant("")
  }

  const selectedDefaultKey = () => {
    const m = config().defaultModel
    return m ? modelKey(m) : ""
  }

  return (
    <div data-task-routing class="flex flex-col gap-2 border-t border-border-weak-base pt-3">
      <div class="flex items-center justify-between gap-2">
        <button
          type="button"
          class="flex items-center gap-1.5 text-12-regular text-text-weak hover:text-text-base cursor-pointer"
          aria-expanded={open()}
          onClick={() => setOpen((v) => !v)}
        >
          <svg
            viewBox="0 0 20 20"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
            style={{ transform: open() ? "rotate(90deg)" : "none", transition: "transform .12s" }}
          >
            <path d="M7 4l6 6-6 6" />
          </svg>
          <span>Task routing</span>
          <span class="text-text-weaker">
            ({MODE_LABELS[config().mode]}
            {config().rules.length > 0 ? `, ${config().rules.length} rule${config().rules.length === 1 ? "" : "s"}` : ""})
          </span>
        </button>

        <div class="flex items-center gap-1" role="radiogroup" aria-label="Task routing mode">
          <For each={ROUTING_MODES}>
            {(mode) => (
              <button
                type="button"
                role="radio"
                aria-checked={config().mode === mode}
                data-routing-mode={mode}
                class={
                  config().mode === mode
                    ? "px-2 py-0.5 rounded text-11-medium bg-surface-raised-base text-text-strong border border-border-base cursor-pointer"
                    : "px-2 py-0.5 rounded text-11-regular text-text-weak hover:text-text-base border border-transparent cursor-pointer"
                }
                onClick={() => setMode(mode)}
              >
                {MODE_LABELS[mode]}
              </button>
            )}
          </For>
        </div>
      </div>

      <Show when={open()}>
        <div class="flex flex-col gap-3 pt-1 text-12-regular">
          <div class="flex items-center justify-between text-11-regular text-text-weaker">
            <span>
              {syncState() === "synced"
                ? "Synced with delegation plugin"
                : syncState() === "loading"
                  ? "Checking plugin..."
                  : "Saved locally (delegation plugin not loaded)"}
            </span>
            <Show when={syncError()}>
              {(err) => <span class="text-text-critical-base">{err()}</span>}
            </Show>
          </div>

          <Show when={config().mode !== "inherit"}>
            <div class="flex flex-col gap-1">
              <div class="text-11-regular text-text-weak">
                {config().mode === "explicit" ? "Target model" : "Fallback model (optional)"}
              </div>
              <div class="flex items-center gap-2">
                <select
                  aria-label="Default routing model"
                  class="flex-1 min-w-0 rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={selectedDefaultKey()}
                  onChange={(e) => setDefaultModelFromKey(e.currentTarget.value, config().defaultModel?.variant)}
                >
                  <option value="">Inherit parent / agent default</option>
                  <For each={models()}>
                    {(m) => (
                      <option value={modelKey(m)}>
                        {providerName(m.providerID)} / {m.name || m.id}
                      </option>
                    )}
                  </For>
                </select>
                <input
                  type="text"
                  aria-label="Default model variant"
                  placeholder="variant"
                  class="w-24 rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={config().defaultModel?.variant ?? ""}
                  disabled={!selectedDefaultKey()}
                  onInput={(e) => setDefaultModelFromKey(selectedDefaultKey(), e.currentTarget.value)}
                />
              </div>
            </div>
          </Show>

          <Show when={config().mode === "auto"}>
            <div class="flex flex-col gap-2">
              <div class="text-11-regular text-text-weak">Routing rules (first matching enabled rule wins)</div>
              <Show when={config().rules.length > 0}>
                <div class="flex flex-col gap-1">
                  <For each={config().rules}>
                    {(rule) => (
                      <div class="flex items-center justify-between gap-2 rounded border border-border-weak-base px-2 py-1">
                        <label class="flex items-center gap-2 min-w-0 flex-1 cursor-pointer">
                          <input
                            type="checkbox"
                            checked={rule.enabled !== false}
                            onChange={() => void commit(toggleRoutingRule(config(), rule.id))}
                          />
                          <span class="truncate text-text-base">
                            {rule.role ? `[${rule.role}] ` : ""}
                            {rule.taskRegex ? `/${rule.taskRegex}/i → ` : "any → "}
                            {formatModelLabel(rule.model)}
                          </span>
                        </label>
                        <button
                          type="button"
                          class="text-11-regular text-text-weak hover:text-text-base cursor-pointer"
                          onClick={() => void commit(removeRoutingRule(config(), rule.id))}
                        >
                          Remove
                        </button>
                      </div>
                    )}
                  </For>
                </div>
              </Show>

              <div class="flex flex-wrap items-center gap-1.5">
                <select
                  aria-label="Rule role"
                  class="rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={ruleRole()}
                  onChange={(e) => setRuleRole(e.currentTarget.value as TaskRole | "")}
                >
                  <option value="">Any role</option>
                  <For each={TASK_ROLES}>{(r) => <option value={r}>{r}</option>}</For>
                </select>
                <input
                  type="text"
                  aria-label="Rule task regex"
                  placeholder="task regex (optional)"
                  class="flex-1 min-w-28 rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={ruleRegex()}
                  onInput={(e) => setRuleRegex(e.currentTarget.value)}
                />
                <select
                  aria-label="Rule model"
                  class="flex-1 min-w-36 rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={ruleModelKey()}
                  onChange={(e) => setRuleModelKey(e.currentTarget.value)}
                >
                  <For each={models()}>
                    {(m) => (
                      <option value={modelKey(m)}>
                        {providerName(m.providerID)} / {m.name || m.id}
                      </option>
                    )}
                  </For>
                </select>
                <input
                  type="text"
                  aria-label="Rule variant"
                  placeholder="variant"
                  class="w-20 rounded border border-border-weak-base bg-background-base px-2 py-1 text-12-regular text-text-base"
                  value={ruleVariant()}
                  onInput={(e) => setRuleVariant(e.currentTarget.value)}
                />
                <Button size="small" variant="outline" disabled={models().length === 0} onClick={addRule}>
                  Add rule
                </Button>
              </div>
            </div>
          </Show>
        </div>
      </Show>
    </div>
  )
}
