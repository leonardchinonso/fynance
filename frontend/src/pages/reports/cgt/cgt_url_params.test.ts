import { describe, expect, it } from "vitest"
import type { CgtPeriod } from "@/api/service"
import {
  cgtPeriodParams,
  defaultCgtPeriod,
  parseCgtBand,
  parseCgtPeriod,
  periodForPreset,
  presetOfPeriod,
} from "./cgt_url_params"

const TODAY = new Date("2026-12-23T12:00:00")
const DEFAULT: CgtPeriod = { kind: "tax-year", taxYear: "2025-26" }

function getter(query: string) {
  const sp = new URLSearchParams(query)
  return (key: string) => sp.get(key) ?? ""
}

function parse(query: string): CgtPeriod {
  return parseCgtPeriod(getter(query), TODAY)
}

describe("parseCgtPeriod", () => {
  it("defaults to the previous tax year when the URL names no period", () => {
    expect(parse("")).toEqual(DEFAULT)
    expect(defaultCgtPeriod(TODAY)).toEqual(DEFAULT)
  })

  it("reads a tax year", () => {
    expect(parse("period=2023-24")).toEqual({ kind: "tax-year", taxYear: "2023-24" })
  })

  it("accepts a well-formed year that is not one of the dropdown presets", () => {
    expect(parse("period=2018-19")).toEqual({ kind: "tax-year", taxYear: "2018-19" })
  })

  it("reads a custom range", () => {
    expect(parse("period=custom&start=2024-06-01&end=2024-09-30")).toEqual({
      kind: "range",
      startDate: "2024-06-01",
      endDate: "2024-09-30",
    })
  })

  it("reads an as-at date from end", () => {
    expect(parse("period=as-at&end=2025-01-31")).toEqual({ kind: "as-at", asAt: "2025-01-31" })
  })

  it.each([
    ["an unknown slug", "period=nonsense"],
    ["a year whose end is not the next year", "period=2024-26"],
    ["a four digit end year", "period=2024-2025"],
    ["a year with trailing junk", "period=2024x-25"],
    ["a custom range without bounds", "period=custom"],
    ["a custom range missing its end", "period=custom&start=2024-06-01"],
    ["a custom range with a malformed start", "period=custom&start=2024-6-1&end=2024-09-30"],
    ["a custom range with a calendar-impossible end", "period=custom&start=2024-06-01&end=2024-02-31"],
    ["an as-at without a date", "period=as-at"],
    ["an as-at with a malformed date", "period=as-at&end=yesterday"],
    ["bounds without a period", "start=2024-06-01&end=2024-09-30"],
  ])("falls back to the default for %s", (_name, query) => {
    expect(parse(query)).toEqual(DEFAULT)
  })
})

describe("cgtPeriodParams", () => {
  it("omits the default period and every bound", () => {
    expect(cgtPeriodParams(DEFAULT, TODAY)).toEqual({ period: null, start: null, end: null })
  })

  it("writes a non-default tax year and clears stale bounds", () => {
    expect(cgtPeriodParams({ kind: "tax-year", taxYear: "2023-24" }, TODAY)).toEqual({
      period: "2023-24",
      start: null,
      end: null,
    })
  })

  it("writes both bounds for a custom range", () => {
    expect(
      cgtPeriodParams({ kind: "range", startDate: "2024-06-01", endDate: "2024-09-30" }, TODAY),
    ).toEqual({ period: "custom", start: "2024-06-01", end: "2024-09-30" })
  })

  it("writes only end for an as-at date", () => {
    expect(cgtPeriodParams({ kind: "as-at", asAt: "2025-01-31" }, TODAY)).toEqual({
      period: "as-at",
      start: null,
      end: "2025-01-31",
    })
  })

  it.each<CgtPeriod>([
    DEFAULT,
    { kind: "tax-year", taxYear: "2022-23" },
    { kind: "range", startDate: "2024-06-01", endDate: "2024-09-30" },
    { kind: "as-at", asAt: "2025-01-31" },
  ])("round trips %j through the URL", (period) => {
    const sp = new URLSearchParams()
    for (const [k, v] of Object.entries(cgtPeriodParams(period, TODAY))) {
      if (v) sp.set(k, v)
    }
    expect(parseCgtPeriod((key) => sp.get(key) ?? "", TODAY)).toEqual(period)
  })
})

describe("parseCgtBand", () => {
  it("keeps an untouched selector as null, distinct from an explicit higher", () => {
    expect(parseCgtBand("")).toBeNull()
    expect(parseCgtBand("higher")).toBe("higher")
    expect(parseCgtBand("basic")).toBe("basic")
  })

  it("ignores unknown values", () => {
    expect(parseCgtBand("middle")).toBeNull()
  })
})

describe("periodForPreset", () => {
  const year: CgtPeriod = { kind: "tax-year", taxYear: "2024-25" }

  it("switching a tax year to custom keeps the year's dates", () => {
    expect(periodForPreset("custom-range", year)).toEqual({
      kind: "range",
      startDate: "2024-04-06",
      endDate: "2025-04-05",
    })
  })

  it("switching a tax year to as-at uses the year's end date", () => {
    expect(periodForPreset("as-at", year)).toEqual({ kind: "as-at", asAt: "2025-04-05" })
  })

  it("switching a range to as-at uses the range end", () => {
    const range: CgtPeriod = { kind: "range", startDate: "2024-06-01", endDate: "2024-09-30" }
    expect(periodForPreset("as-at", range)).toEqual({ kind: "as-at", asAt: "2024-09-30" })
  })

  it("picking a year yields that tax year whatever was selected", () => {
    expect(periodForPreset("2023-24", { kind: "as-at", asAt: "2025-01-31" })).toEqual({
      kind: "tax-year",
      taxYear: "2023-24",
    })
  })
})

describe("presetOfPeriod", () => {
  it("names the dropdown option for each period kind", () => {
    expect(presetOfPeriod(DEFAULT)).toBe("2025-26")
    expect(presetOfPeriod({ kind: "range", startDate: "2024-06-01", endDate: "2024-09-30" })).toBe(
      "custom-range",
    )
    expect(presetOfPeriod({ kind: "as-at", asAt: "2025-01-31" })).toBe("as-at")
  })
})
