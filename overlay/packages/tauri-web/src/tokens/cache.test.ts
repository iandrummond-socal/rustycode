import { test, expect } from "bun:test"
import { cacheHit, cacheHitLabel, rereadLabel } from "./cache"

const t = (input: number, read: number, write: number) => ({ input, cache: { read, write } })

test("cacheHit: no cache activity is none, not 0", () => {
  expect(cacheHit(t(1000, 0, 0))).toBe("none")
  expect(cacheHit(t(0, 0, 0))).toBe("none")
})

test("cacheHit: read only", () => {
  expect(cacheHit(t(200, 800, 0))).toBe(0.8)
})

test("cacheHit: read and write both count in the denominator", () => {
  expect(cacheHit(t(100, 600, 300))).toBe(0.6)
})

test("cacheHit: write only is a 0 hit, not none", () => {
  expect(cacheHit(t(100, 0, 900))).toBe(0)
})

test("cacheHitLabel: rounds to a whole percent", () => {
  expect(cacheHitLabel(t(180, 820, 0))).toBe("Cache hit (last reply): 82%")
  expect(cacheHitLabel(t(1000, 8165, 835))).toBe("Cache hit (last reply): 82%")
  expect(cacheHitLabel(t(1, 2, 0))).toBe("Cache hit (last reply): 67%")
})

test("cacheHitLabel: no cache activity", () => {
  expect(cacheHitLabel(t(500, 0, 0))).toBe("Cache hit (last reply): no cache activity reported")
})

test("rereadLabel: rounds to the nearest 100 with thousands separators", () => {
  expect(rereadLabel(41234)).toBe("Switching models now: re-reads about 41,200 tokens without cache")
  expect(rereadLabel(41250)).toBe("Switching models now: re-reads about 41,300 tokens without cache")
  expect(rereadLabel(1000)).toBe("Switching models now: re-reads about 1,000 tokens without cache")
  expect(rereadLabel(1234567)).toBe("Switching models now: re-reads about 1,234,600 tokens without cache")
})

test("rereadLabel: under 1000 is the exact number", () => {
  expect(rereadLabel(999)).toBe("Switching models now: re-reads about 999 tokens without cache")
  expect(rereadLabel(0)).toBe("Switching models now: re-reads about 0 tokens without cache")
})
