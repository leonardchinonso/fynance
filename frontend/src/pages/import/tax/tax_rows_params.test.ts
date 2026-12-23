import { describe, expect, it } from "vitest"
import { parseOpenRows, serializeOpenRows } from "./tax_rows_params"

const VALID = new Set([0, 1, 2, 5])

describe("parseOpenRows", () => {
  it("is empty when the param is absent", () => {
    expect(parseOpenRows("", VALID)).toEqual(new Set())
  })

  it("reads comma-separated row indexes", () => {
    expect(parseOpenRows("0,5", VALID)).toEqual(new Set([0, 5]))
  })

  it("drops indexes with no row, and anything that is not a plain index", () => {
    expect(parseOpenRows("1,9,-1,x,2.5,,1e1, 2", VALID)).toEqual(new Set([1]))
  })

  it("collapses repeats", () => {
    expect(parseOpenRows("2,2,2", VALID)).toEqual(new Set([2]))
  })
})

describe("serializeOpenRows", () => {
  it("omits the param when nothing is open", () => {
    expect(serializeOpenRows(new Set())).toBeNull()
  })

  it("writes indexes in ascending order", () => {
    expect(serializeOpenRows(new Set([5, 0, 2]))).toBe("0,2,5")
  })

  it("round trips through parse", () => {
    const open = new Set([1, 5])
    expect(parseOpenRows(serializeOpenRows(open) ?? "", VALID)).toEqual(open)
  })
})
