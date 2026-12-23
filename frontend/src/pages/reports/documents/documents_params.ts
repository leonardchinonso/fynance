export type DocSortColumn = "file" | "uploaded"
export type SortDir = "asc" | "desc"
export type OrphanFilter = "all" | "orphaned" | "linked"

export interface DocumentsParams {
  search: string
  accounts: string[]
  state: OrphanFilter
  page: number
  sort: DocSortColumn
  dir: SortDir
}

export type RawDocumentsParams = Partial<
  Record<"q" | "accounts" | "state" | "page" | "sort" | "dir", string | null>
>

export const DEFAULT_SORT: DocSortColumn = "uploaded"

const SORT_COLUMNS: readonly DocSortColumn[] = ["file", "uploaded"]
const STATES: readonly OrphanFilter[] = ["all", "orphaned", "linked"]

/** Direction a column sorts in when first chosen, and the one the URL omits for it. */
export function defaultSortDir(sort: DocSortColumn): SortDir {
  return sort === "uploaded" ? "desc" : "asc"
}

/** Reads the URL values into view state; anything invalid falls back to its default. */
export function resolveDocumentsParams(raw: RawDocumentsParams): DocumentsParams {
  const sort = SORT_COLUMNS.find((c) => c === raw.sort) ?? DEFAULT_SORT
  const dir = raw.dir === "asc" || raw.dir === "desc" ? raw.dir : defaultSortDir(sort)
  const state = STATES.find((s) => s === raw.state) ?? "all"
  const accounts = Array.from(new Set((raw.accounts ?? "").split(",").filter(Boolean)))
  const pageNum = /^\d+$/.test(raw.page ?? "") ? Number(raw.page) : 1
  const page = Number.isSafeInteger(pageNum) && pageNum >= 1 ? pageNum : 1
  return { search: raw.q ?? "", accounts, state, page, sort, dir }
}

/** Every key the page owns, with defaults mapped to null so the writer drops them. */
export function serializeDocumentsParams(p: DocumentsParams): Record<keyof RawDocumentsParams, string | null> {
  return {
    q: p.search || null,
    accounts: p.accounts.length > 0 ? p.accounts.join(",") : null,
    state: p.state === "all" ? null : p.state,
    page: p.page > 1 ? String(p.page) : null,
    sort: p.sort === DEFAULT_SORT ? null : p.sort,
    dir: p.dir === defaultSortDir(p.sort) ? null : p.dir,
  }
}
