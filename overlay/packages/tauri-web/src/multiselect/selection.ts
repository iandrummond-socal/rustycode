// The rules for selecting several sidebar sessions, with no DOM or framework in them so they can be tested alone.
// `order` is the rows as they sit on screen, top to bottom.

export type Selection = { keys: string[]; anchor: string | null }

export const empty: Selection = { keys: [], anchor: null }

/** Cmd click: adds the row, or takes it out if it is already in. The row becomes the anchor for a later range. */
export function toggle(sel: Selection, key: string): Selection {
  const has = sel.keys.includes(key)
  return { keys: has ? sel.keys.filter((k) => k !== key) : [...sel.keys, key], anchor: key }
}

/** Shift click: everything from the anchor to the row. With no anchor (or one that is gone) it is just that row. */
export function range(sel: Selection, key: string, order: string[]): Selection {
  const from = sel.anchor === null ? -1 : order.indexOf(sel.anchor)
  const to = order.indexOf(key)
  if (to === -1) return sel
  if (from === -1) return { keys: [key], anchor: key }
  const [a, b] = from < to ? [from, to] : [to, from]
  return { keys: order.slice(a, b + 1), anchor: sel.anchor }
}

/** Rows that left the list (archived, deleted, scrolled out of the loaded page) stop being selected. */
export function prune(sel: Selection, present: Set<string>): Selection {
  const keys = sel.keys.filter((k) => present.has(k))
  if (keys.length === sel.keys.length) return sel
  return { keys, anchor: sel.anchor !== null && present.has(sel.anchor) ? sel.anchor : null }
}

/** The selected rows in on-screen order, so they archive top to bottom. */
export function inOrder(sel: Selection, order: string[]): string[] {
  const chosen = new Set(sel.keys)
  return order.filter((k) => chosen.has(k))
}

/** What the right-click menu's Archive does for a row: the whole selection if the row is part of a larger one, else just the row. */
export function archiveTargets(sel: Selection, key: string, order: string[]): string[] {
  return sel.keys.length > 1 && sel.keys.includes(key) ? inOrder(sel, order) : [key]
}
