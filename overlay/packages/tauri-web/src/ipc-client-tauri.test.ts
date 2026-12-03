import { beforeEach, describe, expect, mock, test } from "bun:test"

type Call = { cmd: string; args: any }
const calls: Call[] = []
let reply: (cmd: string, args: any) => unknown = () => null
let emit: (payload: unknown) => void = () => {}
const pagehide: Array<() => void> = []

mock.module("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: any) => {
    calls.push({ cmd, args })
    return reply(cmd, args)
  },
}))
mock.module("@tauri-apps/api/event", () => ({
  listen: async (_name: string, handler: (e: { payload: unknown }) => void) => {
    emit = (payload) => handler({ payload })
    return () => {}
  },
}))
;(globalThis as any).window = { addEventListener: (name: string, fn: () => void) => name === "pagehide" && pagehide.push(fn) }

const client = await import("./ipc-client-tauri")
const call = client.invoke as (tag: string, payload?: unknown) => Promise<any>

beforeEach(() => {
  calls.length = 0
  reply = () => null
})

describe("ipc-client-tauri", () => {
  test("invoke goes through desktop_rpc with the tag and payload", async () => {
    reply = () => ({ items: {} })
    expect(await call("StorageItems", { name: "x" })).toEqual({ items: {} })
    expect(calls[0]).toEqual({ cmd: "desktop_rpc", args: { tag: "StorageItems", payload: { name: "x" } } })
  })

  test("no payload is sent as null", async () => {
    await call("AppAwaitInitialization")
    expect(calls[0]?.args.payload).toBeNull()
  })

  test("byte tags use desktop_rpc_bytes and drop the 1-byte prefix", async () => {
    reply = () => new Uint8Array([1, 7, 8, 9]).buffer
    const out = await call("FilesReadPickedFile", { token: "t", path: "/a" })
    expect(calls[0]?.cmd).toBe("desktop_rpc_bytes")
    expect(out).toBeInstanceOf(Uint8Array)
    expect([...out]).toEqual([7, 8, 9])
  })

  test("a missing blob (prefix 0) resolves null", async () => {
    reply = () => new Uint8Array([0]).buffer
    expect(await call("DraftsGetBlob", { id: "nope" })).toBeNull()
  })

  test("DraftsPutBlob sends base64 that round-trips every byte value", async () => {
    const data = Uint8Array.from({ length: 256 }, (_, i) => i)
    await call("DraftsPutBlob", { data })
    const sent = calls[0]?.args.payload.data
    expect(typeof sent.$b64).toBe("string")
    expect([...Uint8Array.from(atob(sent.$b64), (c) => c.charCodeAt(0))]).toEqual([...data])
  })

  test("a clipboard image buffer is decoded from base64 to an ArrayBuffer", async () => {
    reply = () => ({ width: 1, height: 1, buffer: { $b64: btoa("abc") } })
    const out = await call("FilesReadClipboardImage")
    expect(out.buffer).toBeInstanceOf(ArrayBuffer)
    expect(new TextDecoder().decode(out.buffer)).toBe("abc")
  })

  test("listen receives only its own tag and stops after unsubscribe", () => {
    const seen: unknown[] = []
    const off = client.listen("SidecarChanged", (e) => seen.push(e))
    emit({ _tag: "SystemResumed" })
    emit({ _tag: "SidecarChanged", url: "http://a", password: "p" })
    expect(seen).toEqual([{ _tag: "SidecarChanged", url: "http://a", password: "p" }])
    off()
    emit({ _tag: "SidecarChanged", url: "http://b" })
    expect(seen.length).toBe(1)
  })

  test("cancellable rejects at once on an aborted signal and on a later abort", async () => {
    const done = new AbortController()
    done.abort(new Error("already"))
    await expect(client.cancellable("AppReconnectService", undefined, done.signal)).rejects.toThrow("already")

    const later = new AbortController()
    reply = () => new Promise(() => {})
    const pending = client.cancellable("AppReconnectService", undefined, later.signal)
    later.abort(new Error("later"))
    await expect(pending).rejects.toThrow("later")
  })

  test("a rejected desktop_rpc rejects with the error object so .code survives", async () => {
    reply = () => Promise.reject({ code: "unavailable", message: "x" })
    await expect(call("PluginCall")).rejects.toEqual({ code: "unavailable", message: "x" })
  })

  test("onBeforeDispose callbacks run on pagehide", async () => {
    let ran = false
    client.onBeforeDispose(async () => void (ran = true))
    pagehide[0]?.()
    await Promise.resolve()
    expect(ran).toBe(true)
  })
})
