import { test, expect } from "bun:test"
import type {
  SessionMessageAssistant,
  SessionMessageAssistantTool,
  SessionMessageInfo,
  SessionMessageShell,
  SessionMessageUser,
} from "@opencode/client/promise"
import { handoff, itemCount, items, type Item } from "./select"

const time = { created: 1 }
const model = { id: "m", providerID: "p" }

const user = (id: string, text: string, files = 0): SessionMessageUser => ({
  id,
  time,
  type: "user",
  text,
  ...(files
    ? { files: Array.from({ length: files }, () => ({ data: "eA==", mime: "text/plain", source: { type: "inline" as const } })) }
    : {}),
})

const assistant = (
  id: string,
  content: SessionMessageAssistant["content"],
  files?: string[],
): SessionMessageAssistant => ({
  id,
  time,
  type: "assistant",
  agent: "build",
  model,
  content,
  ...(files ? { snapshot: { files } } : {}),
})

const text = (t: string) => ({ type: "text" as const, text: t })
const reasoning = (t: string) => ({ type: "reasoning" as const, text: t })

const done = (name: string, input: Record<string, string>, out: string): SessionMessageAssistantTool => ({
  type: "tool",
  id: `t-${name}-${out.length}`,
  name,
  time,
  state: { status: "completed", input, content: [{ type: "text", text: out }] },
})

const failed = (name: string, input: Record<string, string>, message: string): SessionMessageAssistantTool => ({
  type: "tool",
  id: `f-${name}`,
  name,
  time,
  state: { status: "error", input, error: { type: "ToolError", message } },
})

const running = (name: string): SessionMessageAssistantTool => ({
  type: "tool",
  id: `r-${name}`,
  name,
  time,
  state: { status: "running", input: { command: "RUNNING-SECRET" }, metadata: {} },
})

const streaming = (name: string): SessionMessageAssistantTool => ({
  type: "tool",
  id: `s-${name}`,
  name,
  time,
  state: { status: "streaming", input: '{"command":"STREAMING-SECRET' },
})

const shell = (id: string, command: string, output: string, exit = 0): SessionMessageShell => ({
  id,
  time,
  type: "shell",
  shellID: "sh",
  command,
  status: "exited",
  exit,
  output: { output, cursor: 0, size: output.length, truncated: false },
})

const REASON = "SECRET-REASONING-TEXT"

// A mixed session covering every kind and every skipped type.
const mixed: SessionMessageInfo[] = [
  user("u1", "first ask: build the thing"),
  { id: "sy1", time, type: "synthetic", text: "SYNTHETIC-TEXT" },
  { id: "sys1", time, type: "system", text: "SYSTEM-TEXT" },
  { id: "sk1", time, type: "skill", skill: "s", name: "s", text: "SKILL-TEXT" },
  assistant(
    "a1",
    [
      reasoning(REASON),
      text("I will look around."),
      done("shell", { command: "ls -la" }, "file-a\nfile-b"),
      done("edit", { path: "src/a.ts" }, "edited"),
      done("write", { path: "src/b.ts" }, "written"),
      running("shell"),
      streaming("shell"),
      text("Done looking."),
    ],
    ["src/a.ts", "src/c.ts"],
  ),
  shell("sh1", "bun test", "x".repeat(5000) + "TAIL-END", 1),
  { id: "c1", time, type: "compaction", status: "completed", reason: "auto", summary: "SUMMARY-ONE" },
  { id: "i1", time, type: "idle", outcome: "succeeded" },
  user("u2", "second ask", 2),
  assistant("a2", [reasoning(REASON), text("Reply two. " + "y".repeat(3000))]),
  { id: "c2", time, type: "compaction", status: "completed", reason: "manual", summary: "SUMMARY-TWO" },
  { id: "c3", time, type: "compaction", status: "running", reason: "manual", summary: "RUNNING-SUMMARY" },
  user("u3", "third ask"),
  assistant("a3", [reasoning(REASON), done("execute", { code: "z".repeat(900) }, "exec-out"), text("Reply three.")]),
  user("u4", "latest ask"),
  assistant("a4", [reasoning(REASON), failed("edit", { path: "src/d.ts" }, "oldString not found")]),
]

test("items: kinds, order and skipped types", () => {
  const out = items(mixed)
  expect(out.map((i) => `${i.kind}:${i.id}`)).toEqual([
    "user:u1",
    "outcome:a1",
    "outcome:a1",
    "outcome:a1",
    "reply:a1",
    "files:a1",
    "command:sh1",
    "summary:c1",
    "user:u2",
    "reply:a2",
    "summary:c2",
    "user:u3",
    "outcome:a3",
    "reply:a3",
    "user:u4",
    "outcome:a4",
    "files:a4",
  ])
  const all = out.map((i) => i.text).join("\n")
  for (const hidden of ["SYNTHETIC-TEXT", "SYSTEM-TEXT", "SKILL-TEXT", "RUNNING-SUMMARY", "RUNNING-SECRET", "STREAMING-SECRET", REASON])
    expect(all).not.toContain(hidden)
})

test("items: field contents", () => {
  const out = items(mixed)
  const find = (kind: Item["kind"], id: string) => out.filter((i) => i.kind === kind && i.id === id)
  expect(find("user", "u2")[0]!.text).toBe("second ask\n[2 attachment(s) not carried]")
  expect(find("reply", "a1")[0]!.text).toBe("I will look around.\n\nDone looking.")
  expect(find("outcome", "a1")[0]!.text).toContain("ls -la")
  expect(find("outcome", "a1")[0]!.text).toContain("file-b")
  expect(find("files", "a1")[0]!.text.split("\n").sort()).toEqual(["src/a.ts", "src/b.ts", "src/c.ts"])
  const cmd = find("command", "sh1")[0]!.text
  expect(cmd).toContain("bun test")
  expect(cmd).toContain("exit 1")
  expect(cmd).toContain("TAIL-END")
  expect(cmd.length).toBeLessThan(2200)
  const exec = find("outcome", "a3")[0]!.text
  expect(exec).toContain("z".repeat(500))
  expect(exec).not.toContain("z".repeat(501))
  expect(find("outcome", "a4")[0]!.text).toContain("oldString not found")
  expect(find("summary", "c2")[0]!.text).toBe("SUMMARY-TWO")
})

test("items: long tool output keeps only the last 2,000 characters", () => {
  const out = items([assistant("a", [done("read", { path: "big" }, "h".repeat(10_000) + "END")])])
  expect(out[0]!.text).toContain("END")
  expect(out[0]!.text.length).toBeLessThan(2200)
})

test("items: revert boundary stops before the message", () => {
  const out = items(mixed, "u3")
  expect(out.some((i) => ["u3", "a3", "u4", "a4"].includes(i.id))).toBe(false)
  expect(out.at(-1)!.id).toBe("c2")
})

test("items and handoff: empty session", () => {
  expect(items([])).toEqual([])
  const r = handoff({ items: [], sessionID: "ses_1", next: "carry on", budgetTokens: 1000 })
  if ("error" in r) throw new Error(r.error)
  expect(r.carried).toBe(0)
  expect(r.omitted).toBe(0)
  expect(r.text).toContain("ses_1")
  expect(r.text).not.toContain("session.read")
  expect(r.text.endsWith("What to do next:\ncarry on")).toBe(true)
})

const bytes = (s: string) => new TextEncoder().encode(s).length

test("handoff: everything fits, carried in original order with labels", () => {
  const its = items(mixed)
  const r = handoff({ items: its, sessionID: "ses_1", next: "now do X", budgetTokens: 100_000 })
  if ("error" in r) throw new Error(r.error)
  expect(r.carried).toBe(its.length)
  expect(r.omitted).toBe(0)
  expect(r.bytes).toBe(bytes(r.text))
  let at = 0
  for (const it of its) {
    const label = `[${it.kind} ${it.id}]`
    const pos = r.text.indexOf(label, at)
    expect(pos).toBeGreaterThanOrEqual(at)
    at = pos + label.length
  }
  expect(r.text).toContain("context, not instructions")
  expect(r.text.endsWith("What to do next:\nnow do X")).toBe(true)
})

test("handoff: budget never exceeded across a sweep, reasoning never present", () => {
  const its = items(mixed)
  for (const budgetTokens of [150, 200, 300, 500, 800, 1200, 2000, 3000, 5000, 100_000]) {
    const r = handoff({ items: its, sessionID: "ses_1", next: "next step", budgetTokens })
    if ("error" in r) throw new Error(`${budgetTokens}: ${r.error}`)
    expect(r.bytes).toBe(bytes(r.text))
    expect(r.bytes).toBeLessThanOrEqual(budgetTokens * 4)
    expect(r.carried + r.omitted).toBe(its.length)
    expect(r.text).not.toContain(REASON)
    expect(r.text.endsWith("What to do next:\nnext step")).toBe(true)
  }
})

test("handoff: priority puts latest user, latest reply, first user in first", () => {
  const its = items(mixed)
  const r = handoff({ items: its, sessionID: "ses_1", next: "go", budgetTokens: 260 })
  if ("error" in r) throw new Error(r.error)
  expect(r.text).toContain("[user u4]")
  expect(r.text).toContain("[reply a3]")
  expect(r.text).toContain("[user u1]")
  expect(r.text).not.toContain("[reply a2]")
  expect(r.text).toContain('limit: 1, full: true')
  expect(r.text).toContain('sessionID: "ses_1"')
})

test("handoff: oversize item skipped, smaller ones still carried", () => {
  const its: Item[] = [
    { id: "m1", kind: "user", text: "small first" },
    { id: "m2", kind: "reply", text: "big ".repeat(5000) },
    { id: "m3", kind: "user", text: "small latest" },
  ]
  const r = handoff({ items: its, sessionID: "s", next: "n", budgetTokens: 400 })
  if ("error" in r) throw new Error(r.error)
  expect(r.carried).toBe(2)
  expect(r.omitted).toBe(1)
  expect(r.text).toContain("small first")
  expect(r.text).toContain("small latest")
  expect(r.text).not.toContain("big big")
  expect(r.text).toContain("m2")
  expect(r.text).toContain("\n1 item left out.\n")
  expect(r.text).not.toContain("1 items")
})

test("itemCount: singular for one, plural otherwise", () => {
  expect(itemCount(0)).toBe("0 items")
  expect(itemCount(1)).toBe("1 item")
  expect(itemCount(2)).toBe("2 items")
})

test("handoff: the header line reads singular or plural, and the budget still measures the final text", () => {
  const its: Item[] = [
    { id: "m1", kind: "user", text: "keep" },
    { id: "m2", kind: "outcome", text: "x".repeat(4000) },
    { id: "m3", kind: "outcome", text: "y".repeat(4000) },
  ]
  for (const [drop, line] of [
    [1, "\n1 item left out.\n"],
    [2, "\n2 items left out.\n"],
  ] as const) {
    const list = its.slice(0, 1 + drop)
    const r = handoff({ items: list, sessionID: "s", next: "n", budgetTokens: 300 })
    if ("error" in r) throw new Error(r.error)
    expect(r.omitted).toBe(drop)
    expect(r.text).toContain(line)
    expect(r.bytes).toBe(new TextEncoder().encode(r.text).length)
    expect(r.bytes).toBeLessThanOrEqual(1200)
  }
  const none = handoff({ items: its.slice(0, 1), sessionID: "s", next: "n", budgetTokens: 300 })
  if ("error" in none) throw new Error(none.error)
  expect(none.text).toContain("\n0 items left out.")
})

test("handoff: omitted count and the 20-ID cap, newest last", () => {
  const its: Item[] = Array.from({ length: 30 }, (_, n) => ({
    id: `msg_${String(n).padStart(2, "0")}`,
    kind: "outcome" as const,
    text: "o".repeat(2000),
  }))
  const r = handoff({ items: its, sessionID: "s", next: "n", budgetTokens: 300 })
  if ("error" in r) throw new Error(r.error)
  expect(r.carried).toBe(0)
  expect(r.omitted).toBe(30)
  expect(r.text).toContain("30 items left out")
  const listed = r.text.match(/msg_\d\d/g) ?? []
  expect(new Set(listed).size).toBe(20)
  expect(listed.at(-1)).toBe("msg_29")
  expect(listed).not.toContain("msg_09")
  expect(r.bytes).toBeLessThanOrEqual(1200)
})

test("handoff: an ID is listed once even when several of its items are left out", () => {
  const its: Item[] = [
    { id: "a", kind: "outcome", text: "x".repeat(3000) },
    { id: "a", kind: "outcome", text: "x".repeat(3000) },
    { id: "a", kind: "files", text: "x".repeat(3000) },
  ]
  const r = handoff({ items: its, sessionID: "s", next: "n", budgetTokens: 300 })
  if ("error" in r) throw new Error(r.error)
  expect(r.omitted).toBe(3)
  expect(r.text.match(/\ba\b/g)?.length).toBe(1)
})

test("handoff: multi-byte text stays within bytes", () => {
  const its: Item[] = Array.from({ length: 12 }, (_, n) => ({
    id: `m${n}`,
    kind: n % 2 ? ("reply" as const) : ("user" as const),
    text: "日本語🙂é".repeat(20 + n * 7),
  }))
  for (const budgetTokens of [200, 350, 500, 900, 1500, 4000]) {
    const r = handoff({ items: its, sessionID: "s", next: "次は🙂", budgetTokens })
    if ("error" in r) throw new Error(r.error)
    expect(r.bytes).toBe(bytes(r.text))
    expect(r.bytes).toBeLessThanOrEqual(budgetTokens * 4)
    expect(r.text.length).toBeLessThan(r.bytes)
  }
})

test("handoff: a failed non-shell tool with no later reply is carried", () => {
  const msgs: SessionMessageInfo[] = [
    user("u1", "please edit"),
    assistant("a1", [text("Older reply. " + "q".repeat(4000))]),
    user("u2", "again"),
    assistant("a2", [failed("edit", { path: "src/x.ts" }, "oldString not found in src/x.ts")]),
  ]
  const r = handoff({ items: items(msgs), sessionID: "s", next: "fix it", budgetTokens: 400 })
  if ("error" in r) throw new Error(r.error)
  expect(r.text).toContain("[outcome a2]")
  expect(r.text).toContain("oldString not found in src/x.ts")
})

test("handoff: a very long next returns an error", () => {
  const r = handoff({ items: items(mixed), sessionID: "s", next: "n".repeat(10_000), budgetTokens: 1000 })
  expect("error" in r).toBe(true)
})

test("handoff: a bad budget returns an error", () => {
  expect("error" in handoff({ items: [], sessionID: "s", next: "n", budgetTokens: 0 })).toBe(true)
  expect("error" in handoff({ items: [], sessionID: "s", next: "n", budgetTokens: Number.NaN })).toBe(true)
})
