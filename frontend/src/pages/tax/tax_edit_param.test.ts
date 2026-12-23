import { describe, expect, it } from "vitest"
import { parseEditParam, serializeEditParam } from "./tax_edit_param"
import type { EditParam } from "./tax_edit_param"

const CASES: [string, EditParam][] = [
  ["source/src-1", { kind: "source", sourceId: "src-1" }],
  ["source/new", { kind: "source", sourceId: null }],
  ["record/src-1/rec-9", { kind: "record", sourceId: "src-1", recordId: "rec-9" }],
  ["record/src-1/new", { kind: "record", sourceId: "src-1", recordId: null }],
  ["check/src-1", { kind: "check", sourceId: "src-1" }],
  ["mapping/src-1", { kind: "mapping", sourceId: "src-1" }],
]

describe("parseEditParam", () => {
  it.each(CASES)("reads %s", (raw, expected) => {
    expect(parseEditParam(raw)).toEqual(expected)
  })

  it("returns null when the param is absent or empty", () => {
    expect(parseEditParam(null)).toBeNull()
    expect(parseEditParam("")).toBeNull()
  })

  it.each([
    "nonsense",
    "dialog/src-1",
    "source",
    "source/",
    "record/src-1",
    "record/src-1/",
    "record//rec-9",
    "check/",
    "mapping",
    "source/%E0%A4%A",
  ])("treats %s as no dialog", (raw) => {
    expect(parseEditParam(raw)).toBeNull()
  })

  it.each([
    "source/src-1/extra",
    "source/new/extra",
    "record/src-1/rec-9/extra",
    "check/src-1/rec-9",
    "mapping/src-1/",
  ])("rejects stray segments in %s", (raw) => {
    expect(parseEditParam(raw)).toBeNull()
  })
})

describe("serializeEditParam", () => {
  it.each(CASES)("writes %s", (raw, edit) => {
    expect(serializeEditParam(edit)).toBe(raw)
  })

  it.each(CASES)("round trips %s", (_raw, edit) => {
    expect(parseEditParam(serializeEditParam(edit))).toEqual(edit)
  })

  it("encodes ids containing a slash and round trips them", () => {
    const edit: EditParam = { kind: "record", sourceId: "a/b", recordId: "c d/e" }
    expect(serializeEditParam(edit)).toBe("record/a%2Fb/c%20d%2Fe")
    expect(parseEditParam(serializeEditParam(edit))).toEqual(edit)
  })
})
