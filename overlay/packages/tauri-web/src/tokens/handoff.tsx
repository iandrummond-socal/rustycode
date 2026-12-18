// "Hand off" button and dialog for the Context pane (a RustyCode addition): starts a new session on a chosen model
// whose first message carries a code-selected, budgeted slice of this session's history (./select) plus the user's
// "What next?" text. The old session is never changed. renderTokenSaving() in ./index.ts renders the button.
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack, type Accessor } from "solid-js"
import { Button } from "@opencode/ui/button"
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogTitleGroup } from "@opencode/ui/dialog"
import type { Context, DialogHandle, MountedSession } from "@opencode/plugin/gui"
import type { ModelInfo, ProviderInfo, SessionInfo, SessionMessageInfo } from "@opencode/client/promise"
import { isSessionNotFoundError } from "@opencode/client/promise"
import { SessionID } from "@opencode/schema/session-id"
import { SessionMessage } from "@opencode/schema/session-message"
import { handoff, itemCount, items } from "./select"

type Props = {
  ctx: Context
  session: MountedSession
  messages: Accessor<ReadonlyArray<SessionMessageInfo>>
  info: Accessor<SessionInfo | undefined>
}

const MAX_BUDGET = 16_000
const FALLBACK_CONTEXT = 64_000

const modelKey = (model: { providerID: string; id: string }) => `${model.providerID}\n${model.id}`

export const budgetFor = (model: Pick<ModelInfo, "limit">) =>
  Math.min(MAX_BUDGET, Math.floor((model.limit.context || FALLBACK_CONTEXT) / 4))

const describe = (error: unknown) => {
  if (error instanceof Error) return error.message
  if (typeof error === "object" && error !== null && "message" in error && typeof error.message === "string")
    return error.message
  return String(error)
}

// A tagged error is the server's declared answer, so the request was refused. Anything else (a dropped connection, an
// unexpected status, a malformed reply) leaves it unknown whether the server acted on it.
const unclear = (error: unknown) => !(typeof error === "object" && error !== null && "_tag" in error)

export function HandoffButton(props: Props) {
  const visible = () =>
    !!props.session.id &&
    !!props.info() &&
    !props.info()?.parentID &&
    props.messages().some((message) => message.type === "assistant")
  const disabled = () =>
    !props.session.server.connected || props.session.server.data.session.status(props.session.id) === "running"

  const open = () => {
    const session = props.session
    props.ctx.dialogs.open((dialog) => <HandoffDialog ctx={props.ctx} session={session} dialog={dialog} />)
  }

  return (
    <Show when={visible()}>
      <div>
        <Button variant="outline" size="small" disabled={disabled()} onClick={open}>
          Hand off
        </Button>
      </div>
    </Show>
  )
}

// One frozen submission: a retry sends exactly this, with the same IDs, so it cannot create a second session or
// message. A new model or new text makes a new one.
type Submission = {
  key: string
  model: { providerID: string; id: string }
  directory: string
  agent?: string
  permissions?: SessionInfo["permissions"]
  title: string
  text: string
  sessionID: string
  messageID: string
  created?: SessionInfo
  prompted: boolean
  unclearCreate: boolean
}

function HandoffDialog(props: { ctx: Context; session: MountedSession; dialog: DialogHandle }) {
  const session = props.session
  const id = session.id
  const server = session.server
  const data = () => server.data
  const ref = { directory: session.directory }
  const info = () => data().session.get(id)
  const messages = () => data().session.message.list(id) as ReadonlyArray<SessionMessageInfo>
  const revertID = () => info()?.revert?.messageID

  // History: load every older page before anything is chosen.
  const [loading, setLoading] = createSignal(true)
  const [loadError, setLoadError] = createSignal<string>()
  const abort = new AbortController()
  onCleanup(() => abort.abort())

  const loadAll = async () => {
    setLoadError(undefined)
    setLoading(true)
    const message = data().session.message
    let empty = 0
    try {
      while (message.more(id)) {
        if (abort.signal.aborted) return
        const before = message.list(id).length
        await message.loadMore(id, { all: true, signal: abort.signal })
        if (abort.signal.aborted) return
        if (message.list(id).length > before) {
          empty = 0
          continue
        }
        empty += 1
        if (empty >= 2) throw new Error("Older messages stopped loading before the start of the session.")
      }
    } catch (error) {
      if (!abort.signal.aborted) setLoadError(describe(error))
    } finally {
      if (!abort.signal.aborted) setLoading(false)
    }
  }
  void loadAll()
  // A reconnect can reset the history cursor, so older pages are owed again with nothing loading and no error: load
  // them again. loadAll sets `loading` before its first await, so this cannot re-enter, and two empty passes still end
  // in an error, which stops it.
  createEffect(() => {
    if (loading() || loadError() || !data().session.message.more(id)) return
    untrack(() => void loadAll())
  })

  const complete = () => !loading() && !loadError() && !data().session.message.more(id)
  const boundaryError = () => {
    const revert = revertID()
    if (!revert || !complete()) return
    if (messages().some((message) => message.id === revert)) return
    return "The undo point of this session is not in its loaded history, so the history cannot be cut there."
  }

  // Models: the session location's catalog, enabled and not deprecated, grouped by provider.
  void Promise.all([data().location.provider.sync(ref), data().location.model.sync(ref)]).catch(console.error)
  const usable = createMemo(() =>
    (data().location.model.list(ref) ?? []).filter((model) => model.enabled && model.status !== "deprecated"),
  )
  const groups = createMemo(() => {
    const providers = new Map<string, ProviderInfo>()
    for (const provider of data().location.provider.list(ref) ?? []) providers.set(provider.id, provider)
    return [...providers.values()].flatMap((provider) => {
      const models = usable().filter((model) => model.providerID === provider.id)
      return models.length ? [{ provider, models }] : []
    })
  })
  const listed = (key: string | undefined) =>
    key ? groups().flatMap((group) => group.models).find((model) => modelKey(model) === key) : undefined

  // undefined: not chosen yet, so the session's own model when listed; "": the user chose no model.
  const [picked, setPicked] = createSignal<string>()
  const selected = createMemo<ModelInfo | undefined>(() => {
    const choice = picked()
    if (choice !== undefined) return listed(choice)
    const current = info()?.model
    return current ? listed(modelKey(current)) : undefined
  })
  const providerName = () => {
    const model = selected()
    if (!model) return ""
    return groups().find((group) => group.provider.id === model.providerID)?.provider.name ?? model.providerID
  }

  const [next, setNext] = createSignal("")

  // The history items alone: compared at Confirm to notice a change since the preview.
  const history = createMemo(() => (complete() && !boundaryError() ? items(messages(), revertID()) : undefined))
  const historyKey = createMemo(() => {
    const list = history()
    return list ? JSON.stringify(list) : undefined
  })
  const [seenKey, setSeenKey] = createSignal<string>()
  createEffect(() => {
    const key = historyKey()
    if (key !== undefined && seenKey() === undefined) setSeenKey(key)
  })

  const built = createMemo(() => {
    const list = history()
    const model = selected()
    if (!list || !model) return
    return handoff({ items: list, sessionID: id, next: next(), budgetTokens: budgetFor(model) })
  })
  const preview = () => {
    const result = built()
    return result && !("error" in result) ? result : undefined
  }
  const buildError = () => {
    const result = built()
    return result && "error" in result ? result.error : undefined
  }

  const [sending, setSending] = createSignal(false)
  const [sendError, setSendError] = createSignal<string>()
  const [notice, setNotice] = createSignal<string>()
  let frozen: Submission | undefined

  const canConfirm = () =>
    !!next().trim() &&
    complete() &&
    !boundaryError() &&
    !sending() &&
    !!selected() &&
    !!preview() &&
    server.connected &&
    data().session.status(id) !== "running"

  const freeze = (model: ModelInfo, text: string): Submission => {
    const current = info()
    const key = `${modelKey(model)}\n${text}`
    if (frozen && frozen.key === key) return frozen
    // The session already exists (or may, after an unclear create) on the same model: keep it and send only a new
    // message, so a failed prompt followed by new text cannot leave an empty session behind.
    const previous = frozen
    if (previous && (previous.created || previous.unclearCreate) && modelKey(previous.model) === modelKey(model)) {
      frozen = {
        ...previous,
        key,
        text,
        messageID: SessionMessage.ID.create(),
        prompted: false,
      }
      return frozen
    }
    frozen = {
      key,
      model: { providerID: model.providerID, id: model.id },
      directory: session.directory,
      agent: current?.agent,
      permissions: current?.permissions,
      title: `Handed off from ${current?.title || id}`,
      text,
      // Minted as the app's own data layer mints them, so a retry can reuse them.
      sessionID: SessionID.create(),
      messageID: SessionMessage.ID.create(),
      prompted: false,
      unclearCreate: false,
    }
    return frozen
  }

  const send = async (submission: Submission) => {
    if (!submission.created) {
      if (submission.unclearCreate) {
        try {
          submission.created = await server.client.session.get({ sessionID: submission.sessionID })
        } catch (error) {
          if (!isSessionNotFoundError(error)) throw error
        }
      }
      if (!submission.created) {
        try {
          submission.created = await server.client.session.create({
            id: submission.sessionID,
            model: submission.model,
            agent: submission.agent,
            location: { directory: submission.directory },
            title: submission.title,
            permissions: submission.permissions,
          })
        } catch (error) {
          submission.unclearCreate = unclear(error)
          throw error
        }
        submission.unclearCreate = false
      }
    }
    const created = submission.created
    // A dialog closed mid-send (Escape still closes it) opens no tab and touches no store.
    if (abort.signal.aborted) return
    data().session.remember(created)
    if (!submission.prompted) {
      await server.client.session.prompt({ sessionID: created.id, id: submission.messageID, text: submission.text })
      submission.prompted = true
    }
    if (abort.signal.aborted) return
    props.ctx.tabs.open({ server: server.id, id: created.id }, { focus: true })
    props.dialog.close()
  }

  const confirm = async () => {
    if (!canConfirm()) return
    setSendError(undefined)
    setNotice(undefined)
    // Re-check what may have changed while the dialog sat open.
    if (!server.connected) return setSendError("The server is not connected.")
    if (data().session.status(id) === "running") return setSendError("The session is running. Wait for it to finish.")
    const model = selected()
    if (!model || !listed(modelKey(model))) return setSendError("That model is no longer available. Choose another.")
    const key = historyKey()
    if (key !== seenKey()) {
      setSeenKey(key)
      return setNotice("The session changed since the preview. Check the preview, then confirm again.")
    }
    const result = preview()
    if (!result) return
    const submission = freeze(model, result.text)
    setSending(true)
    try {
      await send(submission)
    } catch (error) {
      setSendError(describe(error))
    } finally {
      setSending(false)
    }
  }

  return (
    <Dialog size="large" preventBackdropDismiss={sending()}>
      <DialogHeader>
        <DialogTitleGroup
          title="Hand off"
          description="Start a new session with a trimmed copy of this session's history. This session is not changed."
        />
      </DialogHeader>
      <DialogBody class="px-4">
        <div class="flex flex-col gap-3 text-12-regular">
          <Show when={loading()}>
            <div class="text-text-weak">Loading history…</div>
          </Show>
          <Show when={loadError()}>
            {(error) => (
              <div class="flex items-center gap-2 text-text-critical-base">
                <span>Could not load the whole history: {error()}</span>
                <Button size="small" variant="neutral" onClick={() => void loadAll()}>
                  Retry
                </Button>
              </div>
            )}
          </Show>
          <Show when={boundaryError()}>{(error) => <div class="text-text-critical-base">{error()}</div>}</Show>

          <label class="flex flex-col gap-1">
            <span class="text-text-weak">Model</span>
            <select
              class="rounded-md border border-border-base bg-background-base px-2 py-1 text-text-strong"
              value={selected() ? modelKey(selected()!) : ""}
              onChange={(event) => setPicked(event.currentTarget.value)}
            >
              <option value="">Choose a model</option>
              <For each={groups()}>
                {(group) => (
                  <optgroup label={group.provider.name}>
                    <For each={group.models}>
                      {(model) => <option value={modelKey(model)}>{model.name}</option>}
                    </For>
                  </optgroup>
                )}
              </For>
            </select>
          </label>

          <label class="flex flex-col gap-1">
            <span class="text-text-weak">What next?</span>
            <textarea
              class="min-h-20 rounded-md border border-border-base bg-background-base p-2 text-text-strong placeholder:text-v2-text-text-faint"
              placeholder="Tell the new model what to do first"
              value={next()}
              onInput={(event) => setNext(event.currentTarget.value)}
            />
          </label>

          <Show when={preview()}>
            {(result) => (
              <>
                <div class="text-text-weak">
                  Carries {itemCount(result().carried)}, about {Math.ceil(result().bytes / 4).toLocaleString()} tokens;{" "}
                  {result().omitted} left out.
                </div>
                <details>
                  <summary class="cursor-pointer text-text-weak">Show what will be sent</summary>
                  <div class="flex flex-col gap-1 pt-2">
                    <div class="text-text-weak">Goes to {providerName()}. Command output can hold sensitive material.</div>
                    <pre class="max-h-64 overflow-auto whitespace-pre-wrap rounded-md bg-background-base p-2 select-text">
                      {result().text}
                    </pre>
                  </div>
                </details>
              </>
            )}
          </Show>
          <Show when={buildError()}>{(error) => <div class="text-text-critical-base">{error()}</div>}</Show>
          <Show when={notice()}>{(text) => <div class="text-text-warning-base">{text()}</div>}</Show>
          <Show when={sendError()}>
            {(error) => <div class="text-text-critical-base">Hand off failed: {error()}</div>}
          </Show>
        </div>
      </DialogBody>
      <DialogFooter>
        <Button variant="ghost" disabled={sending()} onClick={() => props.dialog.close()}>
          Cancel
        </Button>
        <Button variant="submit" disabled={!canConfirm()} onClick={() => void confirm()}>
          {sending() ? "Handing off…" : "Confirm"}
        </Button>
      </DialogFooter>
    </Dialog>
  )
}
