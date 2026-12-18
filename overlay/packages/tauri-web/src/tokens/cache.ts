// Cache figures for the Context tab: the last reply's cache hit rate and what a model switch
// would re-read without cache. Pure helpers; the Context tab patch (tokenSaving() in
// vite.config.ts, via src/tokens/index.ts) uses them.

export type CacheTokens = { input: number; cache: { read: number; write: number } }

export function cacheHit(tokens: CacheTokens): number | "none" {
  const { read, write } = tokens.cache
  if (read + write === 0) return "none"
  return read / (tokens.input + read + write)
}

export function cacheHitLabel(tokens: CacheTokens): string {
  const hit = cacheHit(tokens)
  if (hit === "none") return "Cache hit (last reply): no cache activity reported"
  return `Cache hit (last reply): ${Math.round(hit * 100)}%`
}

export function rereadLabel(total: number): string {
  const n = total >= 1000 ? Math.round(total / 100) * 100 : total
  return `Switching models now: re-reads about ${n.toLocaleString("en-US")} tokens without cache`
}
