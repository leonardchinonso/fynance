import { describe, expect, it } from "vitest"
import { resolveTaxYear, serializeTaxYear } from "./tax_params"

const CURRENT = "2025-26"

describe("resolveTaxYear", () => {
  it("falls back to the current year when the param is absent or empty", () => {
    expect(resolveTaxYear(null, CURRENT)).toBe(CURRENT)
    expect(resolveTaxYear("", CURRENT)).toBe(CURRENT)
  })

  it("keeps a well-formed year", () => {
    expect(resolveTaxYear("2024-25", CURRENT)).toBe("2024-25")
  })

  it("keeps a well-formed year the page has no data for", () => {
    expect(resolveTaxYear("2009-10", CURRENT)).toBe("2009-10")
    expect(resolveTaxYear("2031-32", CURRENT)).toBe("2031-32")
  })

  it("falls back to the current year for malformed values", () => {
    for (const raw of ["abc", "2024", "2024-", "24-25", "2024-2025", "2024-25x", " 2024-25", "2024/25", "2024-26", "2024-24"]) {
      expect(resolveTaxYear(raw, CURRENT)).toBe(CURRENT)
    }
  })
})

describe("serializeTaxYear", () => {
  it("omits the current year so the default stays out of the URL", () => {
    expect(serializeTaxYear(CURRENT, CURRENT)).toBeUndefined()
  })

  it("writes any other year", () => {
    expect(serializeTaxYear("2024-25", CURRENT)).toBe("2024-25")
  })

  it("round-trips through resolveTaxYear", () => {
    for (const year of ["2025-26", "2024-25", "2009-10", "2031-32"]) {
      const written = serializeTaxYear(year, CURRENT)
      expect(resolveTaxYear(written ?? null, CURRENT)).toBe(year)
    }
  })
})
