#!/usr/bin/env bun
// A scripted stand-in for a model, for the desktop buddy's live checks (plans/rustycode-desktop-buddy.md, Task 1.2).
// It speaks the OpenAI-compatible chat completions format on 127.0.0.1 only, so a test OpenCode service can run real
// jobs with no account, no allowance and the same result every time. It is the test config's only provider.
//
// The newest user message that starts with "buddy:" picks the script:
//   buddy:slow [seconds]       streams text for a while (default 20 s), then succeeds
//   buddy:fast                 succeeds at once
//   buddy:fail [seconds]       works for a moment (default 3 s), then fails with a non-retryable error
//   buddy:approval             runs a shell command, which the test config sets to ask for permission
//   buddy:question             asks the user a question with the question tool
//   buddy:subagent [script]    starts a "general" sub-agent whose prompt is "buddy:<script>" (default approval)
//   buddy:cached               succeeds at once; its usage reports 1000 prompt tokens, 800 of them cached
//   buddy:long                 succeeds at once with a reply of about 80,000 characters
//   buddy:help                 lists the scripts
// A script with a tool step calls the tool once; once a tool result follows the prompt, it finishes with text.
// A request with no tools (the title agent) gets a short plain answer.
// A user message that starts with the hand-off header ("This is history from session ...") quotes old turns, so only
// the text after its last "What to do next:" can pick a script; a command quoted above that line never runs.
// Each request is logged with its body size in bytes.
//
// Usage: bun scripts/buddy-fake-model.ts [--port 47831]
// Health check: curl -s http://127.0.0.1:47831/health

type Json = Record<string, unknown>
type Message = { role?: string; content?: unknown; tool_calls?: unknown }
type Tool = { type?: string; function?: { name?: string } }

const portArg = process.argv.indexOf("--port")
const port = Number(portArg >= 0 ? process.argv[portArg + 1] : (process.env.BUDDY_FAKE_PORT ?? 47831))
if (!Number.isInteger(port) || port < 1024 || port > 65535) {
  console.error(`buddy-fake-model: bad port ${port}`)
  process.exit(2)
}

const MODEL = "buddy-fake"
// A second ID for the same scripts, so the test app can switch models for real (scripts/buddy-test-app.sh).
const MODELS = [MODEL, "buddy-fake-2"]
const SCRIPTS = ["slow", "fast", "fail", "approval", "question", "subagent", "cached", "long", "help"] as const
type Script = (typeof SCRIPTS)[number]
const HELP = `Scripts: ${SCRIPTS.map((s) => `buddy:${s}`).join(", ")}. Add seconds after slow or fail, or a script name after subagent.`

function textOf(content: unknown): string {
  if (typeof content === "string") return content
  if (Array.isArray(content))
    return content
      .map((part) => (part && typeof part === "object" && typeof (part as Json).text === "string" ? (part as Json).text : ""))
      .join("\n")
  return ""
}

// The stable opening of the hand-off message (plans/rustycode-token-saving.md, Task 2.1) and its closing marker.
const HANDOFF_HEADER = /^\s*This is history from session\b/i
const HANDOFF_NEXT = "What to do next:"

// The part of a message that may pick a script. A hand-off message quotes old turns, so only what follows its last
// "What to do next:" counts; with no such line, none of it does.
function commandText(content: unknown): string {
  const text = textOf(content)
  if (!HANDOFF_HEADER.test(text)) return text
  const at = text.lastIndexOf(HANDOFF_NEXT)
  return at < 0 ? "" : text.slice(at + HANDOFF_NEXT.length)
}

// Which script runs, its argument, and whether a tool result already follows the prompt that picked it.
function pick(messages: Message[]): { script: Script | "none"; arg?: string; toolDone: boolean } {
  const pattern = /(?:^|\s)buddy:([a-z]+)(?:[ \t]+([A-Za-z0-9.]+))?/
  let index = -1
  // First choice: a user message that starts with the command. A background-result message that echoes a child's
  // prompt does not start with it, so it never restarts the parent's script.
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].role === "user" && /^\s*buddy:[a-z]+/.test(commandText(messages[i].content))) {
      index = i
      break
    }
  }
  if (index < 0) {
    for (let i = messages.length - 1; i >= 0; i--) {
      const text = commandText(messages[i].content)
      if (messages[i].role === "user" && pattern.test(text) && !text.includes("background")) {
        index = i
        break
      }
    }
  }
  if (index < 0) return { script: "none", toolDone: false }
  const match = commandText(messages[index].content).match(pattern)
  const name = match?.[1] as Script
  const toolDone = messages.slice(index + 1).some((m) => m.role === "tool")
  return { script: SCRIPTS.includes(name) ? name : "help", arg: match?.[2], toolDone }
}

function findTool(tools: Tool[], name: string): string | undefined {
  const names = tools.map((t) => t.function?.name).filter((n): n is string => typeof n === "string")
  return names.find((n) => n === name) ?? names.find((n) => n.endsWith(`_${name}`) || n.endsWith(`.${name}`))
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
const seconds = (arg: string | undefined, fallback: number) => {
  const n = Number(arg)
  return Number.isFinite(n) && n >= 0 && n <= 600 ? n : fallback
}

type Plan =
  | { kind: "text"; text: string; delayMs: number; streamMs: number; usage?: Json }
  | { kind: "tool"; name: string; args: Json; delayMs: number }
  | { kind: "error"; delayMs: number }

function plan(body: Json): { plan: Plan; label: string } {
  const messages = (Array.isArray(body.messages) ? body.messages : []) as Message[]
  const tools = (Array.isArray(body.tools) ? body.tools : []) as Tool[]
  if (tools.length === 0) return { plan: { kind: "text", text: "Buddy test job", delayMs: 0, streamMs: 0 }, label: "no-tools" }
  const { script, arg, toolDone } = pick(messages)
  const done = (text: string) => ({ kind: "text" as const, text, delayMs: 300, streamMs: 0 })
  const tool = (name: string, args: Json, label: string) => {
    const found = findTool(tools, name)
    if (!found) return { plan: done(`The ${name} tool was not offered, so the ${label} script cannot run.`), label: `${label}:missing-tool` }
    return { plan: { kind: "tool" as const, name: found, args, delayMs: 1000 }, label: `${label}:tool` }
  }
  switch (script) {
    case "slow": {
      const ms = seconds(arg, 20) * 1000
      return { plan: { kind: "text", text: "Working through the scripted slow job.", delayMs: 0, streamMs: ms }, label: "slow" }
    }
    case "fast":
      return { plan: { kind: "text", text: "Scripted fast job finished.", delayMs: 0, streamMs: 0 }, label: "fast" }
    case "fail":
      return { plan: { kind: "error", delayMs: seconds(arg, 3) * 1000 }, label: "fail" }
    case "approval":
      if (toolDone) return { plan: done("Scripted job finished."), label: "approval:done" }
      return tool("shell", { command: "echo buddy-approval-granted", description: "Scripted command that asks first" }, "approval")
    case "question":
      if (toolDone) return { plan: done("Scripted job finished."), label: "question:done" }
      return tool(
        "question",
        {
          questions: [
            {
              header: "Buddy test",
              question: "Which answer should the scripted job use?",
              options: [
                { label: "Left", description: "Pick the left answer" },
                { label: "Right", description: "Pick the right answer" },
              ],
            },
          ],
        },
        "question",
      )
    case "subagent": {
      if (toolDone) return { plan: done("Scripted job finished."), label: "subagent:done" }
      const child = arg && SCRIPTS.includes(arg as Script) && arg !== "subagent" ? arg : "approval"
      return tool("subagent", { agent: "general", description: "Scripted sub-agent", prompt: `buddy:${child}` }, "subagent")
    }
    case "cached":
      return { plan: { kind: "text", text: "Scripted cached job finished.", delayMs: 0, streamMs: 0, usage: CACHED_USAGE }, label: "cached" }
    case "long":
      return { plan: { kind: "text", text: LONG_TEXT, delayMs: 0, streamMs: 0 }, label: "long" }
    case "help":
      return { plan: done(HELP), label: "help" }
    case "none":
      return { plan: done(`No buddy script found. ${HELP}`), label: "none" }
  }
}

const USAGE: Json = { prompt_tokens: 10, completion_tokens: 10, total_tokens: 20 }
const CACHED_USAGE: Json = { prompt_tokens: 1000, completion_tokens: 10, total_tokens: 1010, prompt_tokens_details: { cached_tokens: 800 } }
// About 80,000 characters: numbered lines, so a reader can tell where a cut fell.
const LONG_TEXT = Array.from({ length: 1600 }, (_, i) => `Long scripted line ${String(i + 1).padStart(4, "0")} of the long reply, padding.`)
  .join(" ")
  .slice(0, 80_000)

function chunk(id: string, model: string, delta: Json, finish: string | null) {
  const value = { id, object: "chat.completion.chunk", created: Math.floor(Date.now() / 1000), model, choices: [{ index: 0, delta, finish_reason: finish }] }
  return `data: ${JSON.stringify(value)}\n\n`
}

// The closing usage chunk, as OpenAI sends it when stream_options.include_usage is set: no choices.
function usageChunk(id: string, model: string, usage: Json) {
  return `data: ${JSON.stringify({ id, object: "chat.completion.chunk", created: Math.floor(Date.now() / 1000), model, choices: [], usage })}\n\n`
}
let counter = 0

async function complete(body: Json, bytes: number): Promise<Response> {
  const { plan: p, label } = plan(body)
  const id = `chatcmpl-buddy-${++counter}`
  const stream = body.stream === true
  // Answer as whichever of our model IDs was asked for, so a switch between them shows in the reply and the log.
  const model = typeof body.model === "string" && MODELS.includes(body.model) ? body.model : MODEL
  const usage = p.kind === "text" && p.usage ? p.usage : USAGE
  console.log(`${new Date().toISOString()} ${label} model=${model} stream=${stream} bytes=${bytes}`)
  if (p.delayMs > 0) await sleep(p.delayMs)
  if (p.kind === "error")
    return Response.json(
      { error: { message: "buddy fake model: scripted failure", type: "invalid_request_error", code: "buddy_scripted_failure" } },
      { status: 400 },
    )
  const toolCall = p.kind === "tool" ? { index: 0, id: `call_buddy_${counter}`, type: "function", function: { name: p.name, arguments: JSON.stringify(p.args) } } : undefined
  if (!stream) {
    const message: Json = { role: "assistant", content: p.kind === "text" ? p.text : null }
    if (toolCall) message.tool_calls = [{ id: toolCall.id, type: "function", function: toolCall.function }]
    return Response.json({
      id,
      object: "chat.completion",
      created: Math.floor(Date.now() / 1000),
      model,
      choices: [{ index: 0, message, finish_reason: toolCall ? "tool_calls" : "stop" }],
      usage,
    })
  }
  let cancelled = false
  const encoder = new TextEncoder()
  const body$ = new ReadableStream({
    async start(controller) {
      const send = (s: string) => {
        if (!cancelled) controller.enqueue(encoder.encode(s))
      }
      send(chunk(id, model, { role: "assistant", content: "" }, null))
      if (toolCall) {
        send(chunk(id, model, { tool_calls: [toolCall] }, null))
        send(chunk(id, model, {}, "tool_calls"))
      } else if (p.kind === "text") {
        const words = p.text.split(" ")
        const ticks = Math.max(1, Math.round(p.streamMs / 500))
        for (let i = 0; i < ticks && !cancelled; i++) {
          const word = i < words.length ? words[i] : "."
          send(chunk(id, model, { content: (i === 0 ? "" : " ") + word }, null))
          if (p.streamMs > 0) await sleep(500)
        }
        if (ticks < words.length) send(chunk(id, model, { content: " " + words.slice(ticks).join(" ") }, null))
        send(chunk(id, model, {}, "stop"))
      }
      send(usageChunk(id, model, usage))
      send("data: [DONE]\n\n")
      if (!cancelled) controller.close()
    },
    cancel() {
      cancelled = true
      console.log(`${new Date().toISOString()} ${label} cancelled by the client`)
    },
  })
  return new Response(body$, { headers: { "content-type": "text/event-stream", "cache-control": "no-cache" } })
}

const server = Bun.serve({
  hostname: "127.0.0.1",
  port,
  idleTimeout: 0,
  async fetch(req) {
    const url = new URL(req.url)
    if (req.method === "GET" && url.pathname === "/health") return new Response("ok\n")
    if (req.method === "GET" && url.pathname.endsWith("/models"))
      return Response.json({ object: "list", data: MODELS.map((id) => ({ id, object: "model", created: 0, owned_by: "buddy-test" })) })
    if (req.method === "POST" && url.pathname.endsWith("/chat/completions")) {
      let body: Json
      let raw = ""
      try {
        raw = await req.text()
        body = JSON.parse(raw) as Json
      } catch {
        return Response.json({ error: { message: "body is not JSON", type: "invalid_request_error" } }, { status: 400 })
      }
      return complete(body, new TextEncoder().encode(raw).byteLength)
    }
    console.log(`${new Date().toISOString()} unhandled ${req.method} ${url.pathname}`)
    return Response.json({ error: { message: `no route ${url.pathname}`, type: "not_found" } }, { status: 404 })
  },
})

console.log(`buddy-fake-model listening on http://127.0.0.1:${server.port} (pid ${process.pid})`)
