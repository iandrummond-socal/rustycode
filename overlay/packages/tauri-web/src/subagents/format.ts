export type SubagentModelRef = {
  id: string
  providerID?: string
  variant?: string
}

export type SubagentSessionMeta = {
  role?: string
  routingMode?: string
  routingReason?: string
  routerVersion?: string
}

export type Session = {
  id: string
  title?: string
  agent?: string
  model?: SubagentModelRef
  metadata?: { subagent?: SubagentSessionMeta } & Record<string, unknown>
}

export function formatSubagentModelPill(model?: SubagentModelRef): string | undefined {
  if (!model?.id?.trim()) return undefined
  const id = model.id.trim()
  const variant = model.variant?.trim()
  return variant ? `${id}#${variant}` : id
}

export function formatSubagentTooltip(session: Session): string {
  const parts: string[] = [session.title?.trim() || "Sub-agent"]
  const pill = formatSubagentModelPill(session.model)
  if (pill) {
    parts.push(session.model?.providerID ? `Model: ${session.model.providerID}/${pill}` : `Model: ${pill}`)
  }
  const meta = session.metadata?.subagent
  if (meta?.routingReason?.trim()) {
    parts.push(`Routing: ${meta.routingReason.trim()}`)
  }
  return parts.join(" — ")
}
