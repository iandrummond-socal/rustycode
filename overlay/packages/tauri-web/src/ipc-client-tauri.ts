import type { Effect } from "effect"
import { invoke as tauriInvoke } from "@tauri-apps/api/core"
import { listen as tauriListen } from "@tauri-apps/api/event"
import type { DesktopRpcClient } from "../../desktop/src/shared/ipc-rpc"
import type { DesktopEvent } from "../../desktop/src/shared/ipc-rpc/events"

// Same five exports and signatures as upstream renderer/ipc-client.ts, spoken over Tauri instead of a MessagePort.
// Kept free of the Effect runtime on purpose, as upstream is (type imports only).

type EventTag = DesktopEvent["_tag"]

type InvokeTag = Exclude<keyof DesktopRpcClient, "DesktopEvents">

type InvokeArgs<Tag extends InvokeTag> = Parameters<DesktopRpcClient[Tag]>

type InvokeResult<Tag extends InvokeTag> =
  ReturnType<DesktopRpcClient[Tag]> extends Effect.Effect<infer Value, unknown> ? Value : never

type EventValue<Tag extends EventTag> = Extract<DesktopEvent, { readonly _tag: Tag }>

// Tags whose reply is raw bytes. Every byte reply carries a 1-byte prefix: 1 = found, 0 = missing.
const BYTE_TAGS = new Set<string>(["FilesReadPickedFile", "DraftsGetBlob"])

const listeners = new Map<EventTag, Set<(value: DesktopEvent) => void>>()

// SAFETY: pagehide only waits for these callbacks to settle and ignores what they resolve to.
// oxlint-disable-next-line anti-slop/no-unknown-returns -- see SAFETY above
const beforeDispose = new Set<() => Promise<unknown> | void>()

const toBase64 = (bytes: Uint8Array) => {
  let binary = ""
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  return btoa(binary)
}

const fromBase64 = (text: string) => Uint8Array.from(atob(text), (char) => char.charCodeAt(0))

// Tauri would serialise a Uint8Array as a JSON number array; send base64 under the same key instead.
const encodePayload = (value: unknown): unknown => {
  if (value instanceof Uint8Array) return { $b64: toBase64(value) }
  if (Array.isArray(value)) return value.map(encodePayload)
  if (value && typeof value === "object")
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, encodePayload(item)]))
  return value
}

const isB64 = (value: unknown): value is { $b64: string } =>
  !!value && typeof value === "object" && typeof (value as { $b64?: unknown }).$b64 === "string"

const decodeResult = (tag: string, value: unknown): unknown => {
  // ClipboardImage.buffer is an ArrayBuffer upstream; Rust sends it as { $b64 }.
  if (tag === "FilesReadClipboardImage" && value && typeof value === "object") {
    const image = value as { buffer?: unknown }
    if (isB64(image.buffer)) return { ...image, buffer: fromBase64(image.buffer.$b64).buffer }
  }
  return value
}

async function request(tag: string, payload: unknown) {
  const body = encodePayload(payload ?? null)

  if (BYTE_TAGS.has(tag)) {
    const buffer = (await tauriInvoke("desktop_rpc_bytes", { tag, payload: body })) as ArrayBuffer
    if (new Uint8Array(buffer)[0] === 0) return null
    return new Uint8Array(buffer, 1)
  }

  return decodeResult(tag, await tauriInvoke("desktop_rpc", { tag, payload: body }))
}

window.addEventListener(
  "pagehide",
  () => void Promise.allSettled([...beforeDispose].map((callback) => callback())),
  { once: true },
)

// One Tauri event carries every desktop event; dispatch by _tag, as upstream does.
void tauriListen<DesktopEvent>("desktop-event", (event) => {
  const value = event.payload
  listeners.get(value._tag)?.forEach((fn) => fn(value))
}).catch(() => undefined)

// SAFETY: as for `beforeDispose`, the callback's result is only awaited, never read.
// oxlint-disable-next-line anti-slop/no-unknown-returns -- see SAFETY above
export function onBeforeDispose(callback: () => Promise<unknown> | void) {
  beforeDispose.add(callback)

  return () => beforeDispose.delete(callback)
}

export function invoke<Tag extends InvokeTag>(tag: Tag, ...payload: InvokeArgs<Tag>): Promise<InvokeResult<Tag>> {
  // SAFETY: Rust replies with the success value of `tag`'s RPC, JSON-native or bytes, as decoded.
  return request(tag, payload[0]) as Promise<InvokeResult<Tag>>
}

export function send<Tag extends InvokeTag>(tag: Tag, ...payload: InvokeArgs<Tag>) {
  void invoke(tag, ...payload).catch(() => undefined)
}

/** Aborting the signal rejects at once. Unlike upstream, the Rust handler is not interrupted. */
export function cancellable<Tag extends InvokeTag>(
  tag: Tag,
  payload: InvokeArgs<Tag>[0],
  signal: AbortSignal | undefined,
): Promise<InvokeResult<Tag>> {
  if (signal?.aborted) return Promise.reject(signal.reason)
  const call = request(tag, payload) as Promise<InvokeResult<Tag>>
  if (!signal) return call

  return new Promise<InvokeResult<Tag>>((resolve, reject) => {
    const onAbort = () => reject(signal.reason)
    signal.addEventListener("abort", onAbort, { once: true })
    call.then(resolve, reject).finally(() => signal.removeEventListener("abort", onAbort))
  })
}

export function listen<Tag extends EventTag>(tag: Tag, listener: (value: EventValue<Tag>) => void) {
  // SAFETY: events dispatch by tag, so this listener only receives `Tag` events.
  const callback = listener as (value: DesktopEvent) => void
  const callbacks = listeners.get(tag) ?? new Set()
  callbacks.add(callback)
  listeners.set(tag, callbacks)

  return () => {
    callbacks.delete(callback)

    if (callbacks.size === 0) listeners.delete(tag)
  }
}
