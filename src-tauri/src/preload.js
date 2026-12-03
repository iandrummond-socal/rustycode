// Tauri's equivalent of Electron's preload: runs before the page and recreates window.electron.
// Rust replaces __BOOTSTRAP__ with {"id":"main","packaged":false,"firstLaunchPending":false}.
(() => {
  const bootstrap = __BOOTSTRAP__
  const call = (tag, payload) => window.__TAURI_INTERNALS__.invoke("desktop_rpc", { tag, payload: payload ?? null })
  // The namespaces the shell reads while mounting (storageSnapshotNames in shared/ipc-transport.ts).
  const names = ["opencode.global.dat", "default.dat", "opencode.window." + bootstrap.id.replace(/[^a-zA-Z0-9._-]/g, "-") + ".dat"]
  const storageSnapshot = Promise.all(
    names.map((name) => call("StorageItems", { name }).then((r) => [name, r]).catch(() => null)),
  ).then((entries) => Object.fromEntries(entries.filter(Boolean)))
  // Page errors go to the Rust log (AppRecordFatalRendererError), so a blank window is diagnosable.
  const report = (error) =>
    call("AppRecordFatalRendererError", {
      error: { error: String(error), url: location.href, platform: "darwin" },
    }).catch(() => {})
  window.addEventListener(
    "error",
    (e) => report((e.error && e.error.stack) || e.message || "resource failed: " + (e.target && (e.target.src || e.target.href))),
    true,
  )
  for (const level of ["warn", "error"]) {
    const original = console[level].bind(console)
    console[level] = (...args) => {
      original(...args)
      report("console." + level + ": " + args.map((a) => (a && a.stack) || String(a)).join(" "))
    }
  }
  // Title-bar drag (W1). Tauri's own drag handler only fires when the exact clicked element carries the
  // attribute, and upstream puts it on a container whose children take the click. Match the closest one instead.
  const NO_DRAG = "button, a, input, textarea, select, [role=button], [role=menuitem], [contenteditable], [data-no-drag], [class*=\"app-region:no-drag\"]"
  const dragRegion = (event) => {
    const target = event.target
    if (!(target instanceof Element)) return null
    const region = target.closest("[data-tauri-drag-region]")
    return region && !target.closest(NO_DRAG) ? region : null
  }
  document.addEventListener(
    "mousedown",
    (event) => {
      if (event.button !== 0 || event.detail > 1 || !dragRegion(event)) return
      window.__TAURI_INTERNALS__.invoke("plugin:window|start_dragging").catch(report)
    },
    true,
  )
  document.addEventListener(
    "dblclick",
    (event) => {
      if (event.button !== 0 || !dragRegion(event)) return
      window.__TAURI_INTERNALS__.invoke("plugin:window|toggle_maximize").catch(report)
    },
    true,
  )
  // External links (C21): a target=_blank anchor or any web link goes to the system browser, never into this window.
  document.addEventListener(
    "click",
    (event) => {
      if (event.defaultPrevented || event.button !== 0) return
      const anchor = event.target instanceof Element ? event.target.closest("a[href]") : null
      if (!anchor) return
      let url
      try {
        url = new URL(anchor.href, location.href)
      } catch {
        return
      }
      if (!["http:", "https:", "mailto:"].includes(url.protocol)) return
      if (url.origin === location.origin) return
      event.preventDefault()
      call("FilesOpenExternal", { url: url.href }).catch(report)
    },
    true,
  )
  // Slash/@ suggestion lists (soak finding). Upstream caps the list at 320 px and, on the new-session screen, gives it no
  // boundary, so on a shorter window it grows up under the title bar. Clamp it to the room above the composer; the list scrolls.
  const TOP_CHROME = 56
  const clampSuggestions = (el) => {
    const room = Math.floor(el.getBoundingClientRect().bottom - TOP_CHROME)
    const current = parseFloat(el.style.maxHeight)
    if (room > 80 && current > room) el.style.maxHeight = room + "px"
  }
  const watchSuggestions = () => {
    let queued = false
    const sweep = () => {
      if (queued) return
      queued = true
      requestAnimationFrame(() => {
        queued = false
        document.querySelectorAll('[data-component="composer-suggestions"]').forEach(clampSuggestions)
      })
    }
    new MutationObserver(sweep).observe(document.documentElement, { subtree: true, childList: true, attributes: true, attributeFilter: ["style"] })
    window.addEventListener("resize", sweep)
  }
  if (document.documentElement) watchSuggestions()
  else document.addEventListener("DOMContentLoaded", watchSuggestions)
  // Notifications (W2). WKWebView's own Notification never shows a banner here, so replace it: the page keeps
  // calling `new Notification(...)`, and the shell shows a real macOS banner. Clicking the banner cannot
  // reach the page with this plugin on macOS, so `onclick` never fires.
  class ShellNotification {
    static permission = "granted"
    static requestPermission() {
      return Promise.resolve("granted")
    }
    constructor(title, options = {}) {
      this.title = String(title)
      this.body = String(options.body ?? "")
      this.tag = String(options.tag ?? "")
      this.onclick = null
      this.onclose = null
      this.onerror = null
      call("ShellNotify", { title: this.title, body: this.body, tag: this.tag }).catch((e) => {
        if (typeof this.onerror === "function") this.onerror(e)
      })
    }
    close() {
      if (typeof this.onclose === "function") this.onclose()
    }
  }
  Object.defineProperty(window, "Notification", { value: ShellNotification, configurable: true, writable: true })
  Object.defineProperty(window, "electron", {
    value: Object.freeze({
      windowID: bootstrap.id,
      bootstrap,
      storageSnapshot,
      plugins: Promise.resolve([]),
      getPathForFile: () => "",
    }),
  })
})()
