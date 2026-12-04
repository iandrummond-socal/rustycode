import { describe, expect, test } from "bun:test"
import { archiveTargets, empty, inOrder, prune, range, toggle } from "./selection"

const order = ["a", "b", "c", "d", "e"]

describe("selection", () => {
  test("cmd click adds a row, again takes it out, and sets the anchor", () => {
    const one = toggle(empty, "b")
    expect(one).toEqual({ keys: ["b"], anchor: "b" })
    const two = toggle(one, "d")
    expect(two.keys).toEqual(["b", "d"])
    expect(toggle(two, "b").keys).toEqual(["d"])
  })

  test("shift click selects from the anchor to the row, either direction", () => {
    const start = toggle(empty, "b")
    expect(range(start, "d", order).keys).toEqual(["b", "c", "d"])
    expect(range(toggle(empty, "d"), "b", order).keys).toEqual(["b", "c", "d"])
    expect(range(start, "d", order).anchor).toBe("b")
  })

  test("shift click with no anchor selects just that row", () => {
    expect(range(empty, "c", order)).toEqual({ keys: ["c"], anchor: "c" })
  })

  test("shift click on a row that is not listed changes nothing", () => {
    const start = toggle(empty, "b")
    expect(range(start, "zzz", order)).toBe(start)
  })

  test("rows that left the list drop out, and a lost anchor is forgotten", () => {
    const sel = { keys: ["a", "b", "c"], anchor: "a" }
    expect(prune(sel, new Set(["b", "c"]))).toEqual({ keys: ["b", "c"], anchor: null })
    expect(prune(sel, new Set(["a", "b", "c", "d"]))).toBe(sel)
  })

  test("archive order follows the screen, not the order of clicking", () => {
    const sel = toggle(toggle(empty, "d"), "b")
    expect(inOrder(sel, order)).toEqual(["b", "d"])
  })

  test("the menu archives the whole selection only from a row inside a larger one", () => {
    const sel = toggle(toggle(empty, "d"), "b")
    expect(archiveTargets(sel, "d", order)).toEqual(["b", "d"])
    expect(archiveTargets(sel, "c", order)).toEqual(["c"])
    expect(archiveTargets(toggle(empty, "b"), "b", order)).toEqual(["b"])
    expect(archiveTargets(empty, "b", order)).toEqual(["b"])
  })
})
