// Checkpoint 6 self-test. Loaded only when the app is launched with OPENCODE_TAURI_SELFTEST=1 (debug builds).
// Runs inside the real WKWebView at tauri://localhost, records pass/fail per check, writes selftest-result.json.
import { parseMarkdown } from "../../session-ui/src/components/markdown-worker"

type Check = { id: string; name: string; ok: boolean; ms: number; detail?: string }

const results: Check[] = []
const rpc = <T = unknown>(tag: string, payload?: unknown) =>
  window.__TAURI_INTERNALS__.invoke("desktop_rpc", { tag, payload: payload ?? null }) as Promise<T>
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

async function check(id: string, name: string, run: () => Promise<string | void>) {
  const start = Date.now()
  try {
    const detail = await run()
    results.push({ id, name, ok: true, ms: Date.now() - start, detail: detail || undefined })
  } catch (error) {
    results.push({ id, name, ok: false, ms: Date.now() - start, detail: String(error instanceof Error ? error.message : error) })
  }
}

function must(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message)
}

async function waitForRoot() {
  for (let i = 0; i < 600; i++) {
    const root = document.getElementById("root")
    if (root && root.children.length > 0) return
    await sleep(100)
  }
  throw new Error("#root never got children within 60 s")
}

type Init = { url: string; password?: string }

async function main() {
  let info: Init | undefined
  let auth: Record<string, string> = {}

  await check("S0", "App UI mounted (#root has children)", async () => {
    await waitForRoot()
  })

  await check("S1", "window.electron.windowID is main", async () => {
    must(window.electron?.windowID === "main", `windowID=${String(window.electron?.windowID)}`)
    must(location.origin === "tauri://localhost", `origin=${location.origin}`)
  })

  await check("S2", "Service: initialise, then /api/info with Basic auth is 200 and 2.4.x", async () => {
    info = await rpc<Init>("AppAwaitInitialization")
    must(info.url, "no url")
    auth = { Authorization: "Basic " + btoa("opencode:" + (info.password ?? "")) }
    const response = await fetch(info.url + "/api/info", { headers: auth })
    const body = (await response.json()) as { version?: string }
    must(response.status === 200, `status ${response.status}`)
    must(String(body.version).startsWith("2.4."), `version ${String(body.version)}`)
    return `version ${body.version}`
  })

  await check("S3", "Storage: update, read back, clear", async () => {
    const name = "selftest.dat"
    await rpc("StorageUpdate", { name, insert: { probe: "1" }, remove: [] })
    const got = await rpc<{ items?: Record<string, string> } | Record<string, unknown>>("StorageItems", { name })
    must(JSON.stringify(got).includes('"probe"'), `StorageItems did not return the key: ${JSON.stringify(got)}`)
    await rpc("StorageClear", { name })
    const after = await rpc("StorageItems", { name })
    must(!JSON.stringify(after).includes('"probe"'), "key survived StorageClear")
  })

  await check("S4", "Drafts: put a blob, set a document that references it, read both back", async () => {
    const bytes = new TextEncoder().encode("selftest-blob")
    const b64 = btoa(String.fromCharCode(...bytes))
    const id = await rpc<string>("DraftsPutBlob", { data: { $b64: b64 } })
    must(typeof id === "string" && id.length > 0, "no blob id")
    const key = "selftest-draft"
    const missing = await rpc<string[]>("DraftsSet", { key, value: JSON.stringify({ blobs: [id] }), strict: true })
    must(Array.isArray(missing), "DraftsSet did not return a list")
    const doc = await rpc("DraftsGet", { key })
    must(doc !== null, "DraftsGet returned nothing")
    const blob = (await window.__TAURI_INTERNALS__.invoke("desktop_rpc_bytes", { tag: "DraftsGetBlob", payload: { id } })) as ArrayBuffer
    const view = new Uint8Array(blob)
    must(view[0] === 1, "blob prefix says missing")
    must(new TextDecoder().decode(view.subarray(1)) === "selftest-blob", "blob bytes differ")
    await rpc("DraftsDelete", { key })
  })

  await check("S5", "Event stream yields a first chunk within 20 s", async () => {
    must(info, "no service")
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 20000)
    try {
      const response = await fetch(info.url + "/api/event", { headers: auth, signal: controller.signal })
      must(response.status === 200, `status ${response.status}`)
      const reader = response.body!.getReader()
      const first = await reader.read()
      must(!first.done && first.value && first.value.byteLength > 0, "stream ended without a chunk")
      await reader.cancel()
      return `${first.value.byteLength} bytes`
    } finally {
      clearTimeout(timer)
    }
  })

  await check("S6", "Terminal transport: session, PTY, connect-token, WebSocket, echo", async () => {
    must(info, "no service")
    const base = info.url
    const json = { ...auth, "content-type": "application/json" }
    const scratch = "/private/tmp/opencode-selftest"
    let sessionID: string | undefined
    let ptyID: string | undefined
    try {
      let r = await fetch(base + "/api/session", { method: "POST", headers: json, body: JSON.stringify({ title: "selftest (delete me)", location: { directory: scratch } }) })
      must(r.status < 300, `session ${r.status}`)
      sessionID = ((await r.json()) as { data: { id: string } }).data.id
      r = await fetch(base + "/api/experimental/session/" + sessionID + "/terminal", { method: "POST", headers: json, body: JSON.stringify({ args: [], title: "selftest", env: {}, cwd: scratch, size: { cols: 80, rows: 24 } }) })
      must(r.status < 300, `pty ${r.status}`)
      ptyID = ((await r.json()) as { data: { id: string } }).data.id
      r = await fetch(base + "/api/experimental/persistent-pty/" + encodeURIComponent(ptyID) + "/connect-token", { method: "POST", headers: { ...auth, "x-opencode-ticket": "1" } })
      must(r.status < 300, `token ${r.status}`)
      const ticket = ((await r.json()) as { data: { ticket: string } }).data.ticket
      const url = new URL(base + "/api/experimental/persistent-pty/" + encodeURIComponent(ptyID) + "/connect")
      url.searchParams.set("ticket", ticket)
      url.searchParams.set("cursor", "0")
      url.searchParams.set("attachment_id", "selftest-" + Date.now())
      url.searchParams.set("takeover", "false")
      url.searchParams.set("input_protocol", "1")
      url.protocol = url.protocol === "https:" ? "wss:" : "ws:"
      const socket = new WebSocket(url)
      socket.binaryType = "arraybuffer"
      let out = ""
      const decoder = new TextDecoder()
      socket.onmessage = (event) => {
        if (typeof event.data !== "string") out += decoder.decode(new Uint8Array(event.data as ArrayBuffer))
      }
      await new Promise<void>((resolve, reject) => {
        socket.onopen = () => resolve()
        socket.onerror = () => reject(new Error("websocket error"))
        setTimeout(() => reject(new Error("websocket open timeout")), 10000)
      })
      await sleep(1500)
      const data = new TextEncoder().encode("echo selftest-ok\r")
      const frame = new Uint8Array(5 + data.length)
      const view = new DataView(frame.buffer)
      frame[0] = 1
      view.setUint16(1, 80)
      view.setUint16(3, 24)
      frame.set(data, 5)
      socket.send(frame)
      const seen = () => /selftest-ok\r?\n/.test(out.replace(/echo selftest-ok/g, ""))
      for (let i = 0; i < 100 && !seen(); i++) await sleep(100)
      socket.close()
      must(seen(), "echo never came back")
    } finally {
      try {
        if (ptyID) await fetch(base + "/api/experimental/persistent-pty/" + encodeURIComponent(ptyID), { method: "DELETE", headers: auth })
        if (sessionID) await fetch(base + "/api/session/" + sessionID, { method: "DELETE", headers: auth })
      } catch {
        // cleanup is best effort; the check above already decided pass or fail
      }
    }
  })

  await check("S6a", "Markdown worker round-trip under tauri://", async () => {
    const html = await parseMarkdown("# hello\n\n- one\n- two\n")
    must(JSON.stringify(html).includes("hello"), `worker reply lacks the heading: ${JSON.stringify(html).slice(0, 120)}`)
  })

  await check("S6b", "ghostty-web WASM loads, and a built .wasm is served as application/wasm", async () => {
    // resolved by path: the package is a dependency of gui-plugins, not of this overlay
    const mod = await import("../../gui-plugins/node_modules/ghostty-web")
    const ghostty = await mod.Ghostty.load()
    must(ghostty, "Ghostty.load() returned nothing")
    // selftest.sh names one built .wasm asset in selftest-wasm.txt (ghostty itself embeds its WASM inline).
    const name = (await (await fetch("/selftest-wasm.txt")).text()).trim()
    // Without the Office viewers the app ships no separate .wasm file, so there is no MIME type to check.
    if (!name) return "ghostty loaded; the build has no separate .wasm asset"
    const head = await fetch("/assets/" + name)
    must(head.status === 200, `wasm asset status ${head.status}`)
    const type = head.headers.get("content-type") ?? ""
    must(type.includes("application/wasm"), `content-type ${type}`)
    return type
  })

  await check("S7", "Clipboard: write text", async () => {
    await rpc("FilesWriteClipboardText", { text: "selftest" })
  })

  // W2: the shell replaces Notification (preload.js) and shows a native banner for this one.
  await check("S8", "Notification: shell polyfill is in place and a banner request is accepted", async () => {
    const N = (window as unknown as { Notification?: { permission: string; requestPermission: () => Promise<string> } & (new (t: string, o?: object) => unknown) }).Notification
    must(typeof N === "function", "no Notification")
    must(N.permission === "granted", `permission ${N.permission}`)
    must((await N.requestPermission()) === "granted", "requestPermission did not grant")
    await rpc("ShellNotify", { title: "RustyCode self-test", body: "A native banner should appear.", tag: "selftest" })
    return "ShellNotify accepted"
  })

  const failed = results.filter((r) => !r.ok)
  const report = { ok: failed.length === 0, origin: location.origin, ua: navigator.userAgent, results }
  await rpc("DebugWriteSelftest", { json: JSON.stringify(report, null, 2) })
  await rpc("DebugExit", { code: failed.length === 0 ? 0 : 1 })
}

main().catch(async (error) => {
  try {
    await rpc("DebugWriteSelftest", { json: JSON.stringify({ ok: false, fatal: String(error), results }, null, 2) })
    await rpc("DebugExit", { code: 1 })
  } catch {
    // nothing left to report to
  }
})

declare global {
  interface Window {
    __TAURI_INTERNALS__: { invoke: (cmd: string, args?: unknown) => Promise<unknown> }
    electron?: { windowID?: string }
  }
}
