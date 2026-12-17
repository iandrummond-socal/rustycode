#!/usr/bin/env bun
// A scripted stand-in for a model, for the desktop pet's live checks (plans/rustycode-desktop-pet.md, Task 1.2).
// It speaks the OpenAI-compatible chat completions format on 127.0.0.1 only, so a test OpenCode service can run real
// jobs with no account, no allowance and the same result every time. It is the test config's only provider.
//
// The newest user message that starts with "pet:" picks the script:
//   pet:slow [seconds]       streams text for a while (default 20 s), then succeeds
//   pet:fast                 succeeds at once
//   pet:fail [seconds]       works for a moment (default 3 s), then fails with a non-retryable error
//   pet:approval             runs a shell command, which the test config sets to ask for permission
//   pet:question             asks the user a question with the question tool
//   pet:subagent [script]    starts a "general" sub-agent whose prompt is "pet:<script>" (default approval)
//   pet:help                 lists the scripts
// A script with a tool step calls the tool once; once a tool result follows the prompt, it finishes with text.
// A request with no tools (the title agent) gets a short plain answer.
//
// Usage: bun scripts/pet-fake-model.ts [--port 47831]
// Health check: curl -s http://127.0.0.1:47831/health

type Json = Record<string, unknown>
type Message = { role?: string; content?: unknown; tool_calls?: unknown }
type Tool = { type?: string; function?: { name?: string } }

const portArg = process.argv.indexOf("--port")
const port = Number(portArg >= 0 ? process.argv[portArg + 1] : (process.env.PET_FAKE_PORT ?? 47831))
if (!Number.isInteger(port) || port < 1024 || port > 65535) {
  console.error(`pet-fake-model: bad port ${port}`)
  process.exit(2)
}

const MODEL = "pet-fake"
const SCRIPTS = ["slow", "fast", "fail", "approval", "question", "subagent", "help"] as const
type Script = (typeof SCRIPTS)[number]
const HELP = `Scripts: ${SCRIPTS.map((s) => `pet:${s}`).join(", ")}. Add seconds after slow or fail, or a script name after subagent.`

function textOf(content: unknown): string {
  if (typeof content === "string") return content
  if (Array.isArray(content))
    return content
      .map((part) => (part && typeof part === "object" && typeof (part as Json).text === "string" ? (part as Json).text : ""))
      .join("\n")
  return ""
}

// Which script runs, its argument, and whether a tool result already follows the prompt that picked it.
function pick(messages: Message[]): { script: Script | "none"; arg?: string; toolDone: boolean } {
  const pattern = /(?:^|\s)pet:([a-z]+)(?:[ \t]+([A-Za-z0-9.]+))?/
  let index = -1
  // First choice: a user message that starts with the command. A background-result message that echoes a child's
  // prompt does not start with it, so it never restarts the parent's script.
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].role === "user" && /^\s*pet:[a-z]+/.test(textOf(messages[i].content))) {
      index = i
      break
    }
  }
  if (index < 0) {
    for (let i = messages.length - 1; i >= 0; i--) {
      const text = textOf(messages[i].content)
      if (messages[i].role === "user" && pattern.test(text) && !text.includes("background")) {
        index = i
        break
      }
    }
  }
  if (index < 0) return { script: "none", toolDone: false }
  const match = textOf(messages[index].content).match(pattern)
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
  | { kind: "text"; text: string; delayMs: number; streamMs: number }
  | { kind: "tool"; name: string; args: Json; delayMs: number }
  | { kind: "error"; delayMs: number }

function plan(body: Json): { plan: Plan; label: string } {
  const messages = (Array.isArray(body.messages) ? body.messages : []) as Message[]
  const tools = (Array.isArray(body.tools) ? body.tools : []) as Tool[]
  if (tools.length === 0) return { plan: { kind: "text", text: "Pet test job", delayMs: 0, streamMs: 0 }, label: "no-tools" }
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
      return tool("shell", { command: "echo pet-approval-granted", description: "Scripted command that asks first" }, "approval")
    case "question":
      if (toolDone) return { plan: done("Scripted job finished."), label: "question:done" }
      return tool(
        "question",
        {
          questions: [
            {
              header: "Pet test",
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
      return tool("subagent", { agent: "general", description: "Scripted sub-agent", prompt: `pet:${child}` }, "subagent")
    }
    case "help":
      return { plan: done(HELP), label: "help" }
    case "none":
      return { plan: done(`No pet script found. ${HELP}`), label: "none" }
  }
}

const USAGE = { prompt_tokens: 10, completion_tokens: 10, total_tokens: 20 }

function chunk(id: string, delta: Json, finish: string | null) {
  const value = { id, object: "chat.completion.chunk", created: Math.floor(Date.now() / 1000), model: MODEL, choices: [{ index: 0, delta, finish_reason: finish }] }
  return `data: ${JSON.stringify(value)}\n\n`
}

// The closing usage chunk, as OpenAI sends it when stream_options.include_usage is set: no choices.
function usageChunk(id: string) {
  return `data: ${JSON.stringify({ id, object: "chat.completion.chunk", created: Math.floor(Date.now() / 1000), model: MODEL, choices: [], usage: USAGE })}\n\n`
}
let counter = 0

async function complete(body: Json): Promise<Response> {
  const { plan: p, label } = plan(body)
  const id = `chatcmpl-pet-${++counter}`
  const stream = body.stream === true
  console.log(`${new Date().toISOString()} ${label} stream=${stream}`)
  if (p.delayMs > 0) await sleep(p.delayMs)
  if (p.kind === "error")
    return Response.json(
      { error: { message: "pet fake model: scripted failure", type: "invalid_request_error", code: "pet_scripted_failure" } },
      { status: 400 },
    )
  const toolCall = p.kind === "tool" ? { index: 0, id: `call_pet_${counter}`, type: "function", function: { name: p.name, arguments: JSON.stringify(p.args) } } : undefined
  if (!stream) {
    const message: Json = { role: "assistant", content: p.kind === "text" ? p.text : null }
    if (toolCall) message.tool_calls = [{ id: toolCall.id, type: "function", function: toolCall.function }]
    return Response.json({
      id,
      object: "chat.completion",
      created: Math.floor(Date.now() / 1000),
      model: MODEL,
      choices: [{ index: 0, message, finish_reason: toolCall ? "tool_calls" : "stop" }],
      usage: USAGE,
    })
  }
  let cancelled = false
  const encoder = new TextEncoder()
  const body$ = new ReadableStream({
    async start(controller) {
      const send = (s: string) => {
        if (!cancelled) controller.enqueue(encoder.encode(s))
      }
      send(chunk(id, { role: "assistant", content: "" }, null))
      if (toolCall) {
        send(chunk(id, { tool_calls: [toolCall] }, null))
        send(chunk(id, {}, "tool_calls"))
      } else if (p.kind === "text") {
        const words = p.text.split(" ")
        const ticks = Math.max(1, Math.round(p.streamMs / 500))
        for (let i = 0; i < ticks && !cancelled; i++) {
          const word = i < words.length ? words[i] : "."
          send(chunk(id, { content: (i === 0 ? "" : " ") + word }, null))
          if (p.streamMs > 0) await sleep(500)
        }
        if (ticks < words.length) send(chunk(id, { content: " " + words.slice(ticks).join(" ") }, null))
        send(chunk(id, {}, "stop"))
      }
      send(usageChunk(id))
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
      return Response.json({ object: "list", data: [{ id: MODEL, object: "model", created: 0, owned_by: "pet-test" }] })
    if (req.method === "POST" && url.pathname.endsWith("/chat/completions")) {
      let body: Json
      try {
        body = (await req.json()) as Json
      } catch {
        return Response.json({ error: { message: "body is not JSON", type: "invalid_request_error" } }, { status: 400 })
      }
      return complete(body)
    }
    console.log(`${new Date().toISOString()} unhandled ${req.method} ${url.pathname}`)
    return Response.json({ error: { message: `no route ${url.pathname}`, type: "not_found" } }, { status: 404 })
  },
})

console.log(`pet-fake-model listening on http://127.0.0.1:${server.port} (pid ${process.pid})`)
