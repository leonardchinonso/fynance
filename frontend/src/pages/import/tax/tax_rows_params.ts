/**
 * Expanded preview rows as the `open` param: ascending row `index` values,
 * comma-separated. `index` is the row's position in the stored import entry
 * (the same key `kept` is cached under), so it survives a refresh of `?entry=`.
 */
export function parseOpenRows(raw: string, validIndexes: ReadonlySet<number>): Set<number> {
  const open = new Set<number>()
  for (const part of raw.split(",")) {
    if (!/^\d+$/.test(part)) continue
    const index = Number(part)
    if (validIndexes.has(index)) open.add(index)
  }
  return open
}

/** `null` when no row is open, so the param is dropped. */
export function serializeOpenRows(open: ReadonlySet<number>): string | null {
  if (open.size === 0) return null
  return [...open].sort((a, b) => a - b).join(",")
}
