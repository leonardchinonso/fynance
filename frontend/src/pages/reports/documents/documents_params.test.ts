import { describe, expect, it } from "vitest"
import {
  resolveDocumentsParams,
  serializeDocumentsParams,
  type DocumentsParams,
  type RawDocumentsParams,
} from "./documents_params"

function fromQuery(qs: string): DocumentsParams {
  const sp = new URLSearchParams(qs)
  return resolveDocumentsParams({
    q: sp.get("q"),
    accounts: sp.get("accounts"),
    state: sp.get("state"),
    page: sp.get("page"),
    sort: sp.get("sort"),
    dir: sp.get("dir"),
  })
}

function toQuery(p: DocumentsParams): string {
  const sp = new URLSearchParams()
  for (const [k, v] of Object.entries(serializeDocumentsParams(p))) {
    if (v != null) sp.set(k, v)
  }
  return sp.toString()
}

const DEFAULTS: DocumentsParams = {
  search: "",
  accounts: [],
  state: "all",
  page: 1,
  sort: "uploaded",
  dir: "desc",
}

describe("resolveDocumentsParams", () => {
  it("returns the page defaults for an empty URL", () => {
    expect(fromQuery("")).toEqual(DEFAULTS)
    expect(resolveDocumentsParams({})).toEqual(DEFAULTS)
  })

  it("reads every param", () => {
    expect(fromQuery("q=statement&accounts=a1,a2&state=orphaned&page=3&sort=file&dir=desc")).toEqual({
      search: "statement",
      accounts: ["a1", "a2"],
      state: "orphaned",
      page: 3,
      sort: "file",
      dir: "desc",
    })
  })

  it("falls back silently on invalid state, sort and dir", () => {
    const p = fromQuery("state=bogus&sort=size&dir=sideways")
    expect(p.state).toBe("all")
    expect(p.sort).toBe("uploaded")
    expect(p.dir).toBe("desc")
  })

  it("defaults the direction to the sort column's natural one", () => {
    expect(fromQuery("sort=file").dir).toBe("asc")
    expect(fromQuery("sort=uploaded").dir).toBe("desc")
    expect(fromQuery("dir=asc")).toMatchObject({ sort: "uploaded", dir: "asc" })
  })

  it.each(["0", "-2", "abc", "2.5", "3x", "", "1e3", "99999999999999999999"])(
    "clamps page %j to 1",
    (page) => {
      expect(resolveDocumentsParams({ page }).page).toBe(1)
    },
  )

  it("accepts a deep page number as is", () => {
    expect(fromQuery("page=9").page).toBe(9)
  })

  it("drops empty and duplicate account ids", () => {
    expect(fromQuery("accounts=a1,,a2,a1,").accounts).toEqual(["a1", "a2"])
    expect(fromQuery("accounts=").accounts).toEqual([])
  })

  it("keeps the no-account sentinel as an account id", () => {
    expect(fromQuery("accounts=__none__,a1").accounts).toEqual(["__none__", "a1"])
  })

  it("treats null raw values as absent", () => {
    const raw: RawDocumentsParams = { q: null, accounts: null, state: null, page: null, sort: null, dir: null }
    expect(resolveDocumentsParams(raw)).toEqual(DEFAULTS)
  })
})

describe("serializeDocumentsParams", () => {
  it("omits every default", () => {
    expect(toQuery(DEFAULTS)).toBe("")
    expect(Object.values(serializeDocumentsParams(DEFAULTS)).every((v) => v === null)).toBe(true)
  })

  it("omits the natural direction of the chosen sort column", () => {
    expect(toQuery({ ...DEFAULTS, sort: "file", dir: "asc" })).toBe("sort=file")
    expect(toQuery({ ...DEFAULTS, sort: "file", dir: "desc" })).toBe("sort=file&dir=desc")
    expect(toQuery({ ...DEFAULTS, dir: "asc" })).toBe("dir=asc")
  })

  it("writes page only beyond the first", () => {
    expect(toQuery({ ...DEFAULTS, page: 1 })).toBe("")
    expect(toQuery({ ...DEFAULTS, page: 4 })).toBe("page=4")
  })

  it("writes accounts comma-separated and omits an empty list", () => {
    expect(toQuery({ ...DEFAULTS, accounts: ["a1", "a2"] })).toBe("accounts=a1%2Ca2")
    expect(toQuery({ ...DEFAULTS, accounts: [] })).toBe("")
  })
})

describe("round trip", () => {
  const cases: DocumentsParams[] = [
    DEFAULTS,
    { ...DEFAULTS, search: "march 2025", state: "linked" },
    { ...DEFAULTS, accounts: ["a1", "__none__"], page: 2 },
    { search: "x&y=z", accounts: ["a2"], state: "orphaned", page: 7, sort: "file", dir: "desc" },
    { ...DEFAULTS, sort: "file", dir: "asc" },
    { ...DEFAULTS, sort: "uploaded", dir: "asc" },
  ]

  it.each(cases.map((c) => [toQuery(c), c] as const))("restores %j", (query, params) => {
    expect(fromQuery(query)).toEqual(params)
  })
})
