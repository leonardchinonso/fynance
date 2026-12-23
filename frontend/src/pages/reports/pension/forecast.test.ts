import { describe, it, expect } from "vitest"
import type { MonthAmount } from "@/bindings/MonthAmount"
import type { TaxConfigEntry } from "@/bindings/TaxConfigEntry"
import {
  bandsFromConfig,
  buildForecast,
  defaultContribution,
  formatYearsMonths,
  type ForecastInputs,
  type IncomeTaxBands,
} from "./forecast"

// Synthetic band set mirroring the seeded statutory figures: PA 12570, basic
// band 37700 wide, higher to 125140, then 20/40/45. Every figure below is
// invented and chosen to round exactly.
const BANDS: IncomeTaxBands = {
  personalAllowance: "12570.00",
  basicRateLimit: "37700.00",
  higherRateLimit: "125140.00",
  basicRate: "0.20",
  higherRate: "0.40",
  additionalRate: "0.45",
}

const LSA = "268275.00"

function inputs(over: Partial<ForecastInputs> = {}): ForecastInputs {
  return {
    startingPot: "0",
    monthlyContribution: "0",
    horizonMonths: 0,
    realReturnPct: 0,
    monthlyWithdrawal: "0",
    statePensionPerYear: "0",
    ...over,
  }
}

function configEntry(rateKind: string, over: Partial<TaxConfigEntry> = {}): TaxConfigEntry {
  return {
    tax_year: "2026-27",
    kind: "income",
    rate_kind: rateKind,
    valid_from: "2026-04-06",
    valid_to: "2027-04-05",
    amount: null,
    rate: null,
    updated_at: null,
    ...over,
  }
}

function monthsOf(pairs: [string, string][]): MonthAmount[] {
  return pairs.map(([month, amount]) => ({ month, amount }))
}

describe("bandsFromConfig", () => {
  it("reads the six income keys, amount for allowances and rate for rates", () => {
    const entries = [
      configEntry("personal_allowance", { amount: "12570.00" }),
      configEntry("basic_rate_limit", { amount: "37700.00" }),
      configEntry("higher_rate_limit", { amount: "125140.00" }),
      configEntry("basic_rate", { rate: "0.20" }),
      configEntry("higher_rate", { rate: "0.40" }),
      configEntry("additional_rate", { rate: "0.45" }),
      // Noise the picker must ignore.
      configEntry("psa_basic", { amount: "1000" }),
      { ...configEntry("basic", { rate: "0.20" }), kind: "rate" },
      { ...configEntry("pension_annual_allowance", { amount: "60000" }), kind: "pension" },
    ]
    expect(bandsFromConfig(entries)).toEqual(BANDS)
  })

  it("returns null when any key is missing", () => {
    const entries = [
      configEntry("personal_allowance", { amount: "12570" }),
      configEntry("basic_rate_limit", { amount: "37700" }),
    ]
    expect(bandsFromConfig(entries)).toBeNull()
  })

  it("takes the latest valid_from when a year carries two rows", () => {
    const entries = [
      configEntry("basic_rate", { rate: "0.20", valid_from: "2026-04-06", valid_to: "2026-10-31" }),
      configEntry("basic_rate", { rate: "0.21", valid_from: "2026-11-01", valid_to: "2027-04-05" }),
      configEntry("personal_allowance", { amount: "12570" }),
      configEntry("basic_rate_limit", { amount: "37700" }),
      configEntry("higher_rate_limit", { amount: "125140" }),
      configEntry("higher_rate", { rate: "0.40" }),
      configEntry("additional_rate", { rate: "0.45" }),
    ]
    expect(bandsFromConfig(entries)?.basicRate).toBe("0.21")
  })
})

describe("defaultContribution", () => {
  it("averages the last six months with data, skipping paused months", () => {
    const months = monthsOf([
      ["2026-04", "1000.00"],
      ["2026-05", "0"],
      ["2026-06", "1000.00"],
      ["2026-07", "1000.00"],
      ["2026-08", "1000.00"],
      ["2026-09", "1000.00"],
      ["2026-10", "1000.00"],
      ["2026-11", "1000.00"],
      ["2026-12", "1000.00"],
    ])
    expect(defaultContribution(months)).toEqual({ value: "1000.00", basis: "six-month average" })
  })

  it("averages only the last six months with data when more exist", () => {
    const months = monthsOf([
      ["2026-04", "6000.00"],
      ["2026-05", "6000.00"],
      ["2026-06", "6000.00"],
      ["2026-07", "1000.00"],
      ["2026-08", "1000.00"],
      ["2026-09", "1000.00"],
      ["2026-10", "1000.00"],
      ["2026-11", "1000.00"],
      ["2026-12", "1000.00"],
    ])
    expect(defaultContribution(months)).toEqual({ value: "1000.00", basis: "six-month average" })
  })

  it("falls back to the most recent month with data below three months", () => {
    const months = monthsOf([
      ["2026-04", "0"],
      ["2026-05", "1500.00"],
      ["2026-06", "0"],
      ["2026-07", "2000.00"],
    ])
    expect(defaultContribution(months)).toEqual({ value: "2000.00", basis: "latest month" })
  })

  it("is zero when the year has no data at all", () => {
    expect(defaultContribution(monthsOf([["2026-04", "0"], ["2026-05", "0"]]))).toEqual({
      value: "0",
      basis: "no data",
    })
  })
})

describe("formatYearsMonths", () => {
  it("renders whole years plus months", () => {
    expect(formatYearsMonths(120)).toBe("10y 0m")
    expect(formatYearsMonths(14)).toBe("1y 2m")
    expect(formatYearsMonths(0)).toBe("0y 0m")
  })
})

describe("buildForecast: accumulation", () => {
  it("accumulates exactly at zero real return", () => {
    const result = buildForecast(
      inputs({ startingPot: "10000.00", monthlyContribution: "1000.00", horizonMonths: 12 }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.points).toHaveLength(13)
    expect(result.points[0].pot).toBe(10000)
    expect(result.points[12].pot).toBe(22000)
    expect(result.retirement.potBeforeTaxFreeCash).toBe("22000.00")
    // 25% of 22000 is 5500, under the lump-sum cap.
    expect(result.retirement.taxFreeCash).toBe("5500.00")
    expect(result.retirement.cappedByAllowance).toBe(false)
    expect(result.retirement.potAfterTaxFreeCash).toBe("16500.00")
    // Withdrawal off: no drawdown phase and no withdrawal tax.
    expect(result.withdrawalTax).toBeNull()
    expect(result.depletedMonth).toBeNull()
  })

  it("compounds the annual rate monthly: twelve months multiply the pot by 1 + r", () => {
    const result = buildForecast(
      inputs({ startingPot: "10000.00", horizonMonths: 12, realReturnPct: 12 }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    // The monthly rate is (1.12)^(1/12) - 1 ≈ 0.0094888, not 12%/12 = 0.01:
    // month 1 rounds to 10000 * 1.0094888 = 10094.89.
    expect(result.points[1].pot).toBeCloseTo(10094.89, 2)
    // Twelve compounded months land within rounding of 10000 * 1.12.
    expect(result.points[12].pot).toBeCloseTo(11200, 0)
  })

  it("is the plan's 'contributions stop before retirement' case: the tax-free cash comes out at the marker and the remainder draws down", () => {
    // No current age, so the marker sits at the contribution horizon (month
    // 10) and the remaining years are pure drawdown.
    const result = buildForecast(
      inputs({
        startingPot: "50000.00",
        monthlyContribution: "500.00",
        horizonMonths: 10,
        monthlyWithdrawal: "1000.00",
      }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.retirement.month).toBe(10)
    expect(result.retirement.potBeforeTaxFreeCash).toBe("55000.00")
    // The 25% tax-free cash (13750) leaves the pot at the marker, so the
    // series steps down from 55000 to 41250 - 1000 at month 11.
    expect(result.points[10].pot).toBe(55000)
    expect(result.points[11].pot).toBe(40250)
    expect(result.retirement.taxFreeCash).toBe("13750.00")
    expect(result.retirement.potAfterTaxFreeCash).toBe("41250.00")
    // Zero return: drawdown runs from the remaining 41250.
    expect(result.points[20].pot).toBe(31250)
    // 41250 / 1000 per month empties the pot at month 52, with the zero shown.
    expect(result.depletedMonth).toBe(52)
    expect(result.points[51].pot).toBe(250)
    expect(result.points[52].pot).toBe(0)
    expect(result.drawdownCapped).toBe(false)
  })
})

describe("buildForecast: retirement age", () => {
  it("places the marker at (retirement age - current age) × 12 months", () => {
    const result = buildForecast(
      inputs({
        startingPot: "10000.00",
        monthlyContribution: "1000.00",
        horizonMonths: 120,
        currentAge: 40,
        retirementAge: 45,
      }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.retirement.month).toBe(60)
    expect(result.retirement.potBeforeTaxFreeCash).toBe("70000.00")
    // No withdrawal: the series stops at the marker.
    expect(result.points).toHaveLength(61)
    expect(result.depletedMonth).toBeNull()
  })

  it("ends contributions at the marker when retirement comes before the horizon", () => {
    const result = buildForecast(
      inputs({
        startingPot: "0",
        monthlyContribution: "1000.00",
        horizonMonths: 60,
        currentAge: 40,
        retirementAge: 42,
      }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.retirement.month).toBe(24)
    expect(result.retirement.potBeforeTaxFreeCash).toBe("24000.00")
    expect(result.points).toHaveLength(25)
  })

  it("keeps the pot growing from the horizon to the marker when retirement comes after it", () => {
    const result = buildForecast(
      inputs({
        startingPot: "0",
        monthlyContribution: "1000.00",
        horizonMonths: 6,
        currentAge: 40,
        retirementAge: 42,
      }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    // Contributions stop at month 6 (6000 in); the pot then runs to the
    // month-24 marker untouched, so at zero return it is flat, not growing
    // with contributions.
    expect(result.points[6].pot).toBe(6000)
    expect(result.retirement.month).toBe(24)
    expect(result.retirement.potBeforeTaxFreeCash).toBe("6000.00")
    expect(result.points).toHaveLength(25)
  })
})

describe("buildForecast: drawdown to zero", () => {
  it("runs from a zero horizon until the pot is empty", () => {
    const result = buildForecast(
      inputs({ startingPot: "10000.00", monthlyWithdrawal: "2500.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.retirement.potBeforeTaxFreeCash).toBe("10000.00")
    // The 25% tax-free cash (2500) is taken at the month-0 marker, so the
    // remaining 7500 empties at month 3.
    expect(result.depletedMonth).toBe(3)
    expect(result.points[3].pot).toBe(0)
    expect(result.points).toHaveLength(4)
  })
})

describe("buildForecast: tax-free cash cap", () => {
  it("caps at the lump-sum allowance when 25% of the pot exceeds it", () => {
    const result = buildForecast(
      inputs({ startingPot: "1200000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    // 25% of 1200000 is 300000, over the 268275 cap.
    expect(result.retirement.taxFreeCash).toBe("268275.00")
    expect(result.retirement.cappedByAllowance).toBe(true)
    expect(result.retirement.potAfterTaxFreeCash).toBe("931725.00")
  })

  it("takes 25% of the pot when that is under the cap", () => {
    const result = buildForecast(
      inputs({ startingPot: "400000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(result.retirement.taxFreeCash).toBe("100000.00")
    expect(result.retirement.cappedByAllowance).toBe(false)
  })

  it("leaves the 25% figure uncapped when the year has no allowance configured", () => {
    const result = buildForecast(
      inputs({ startingPot: "1200000.00" }),
      { lumpSumAllowance: null, bands: BANDS },
    )
    expect(result.retirement.taxFreeCash).toBe("300000.00")
    expect(result.retirement.cappedByAllowance).toBe(false)
  })
})

describe("buildForecast: withdrawal tax", () => {
  it("slices the withdrawal across all three bands", () => {
    const result = buildForecast(
      inputs({ startingPot: "500000.00", monthlyWithdrawal: "12000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    const tax = result.withdrawalTax!
    // Annual 144000, PA 12570 first: taxable 131430.
    // basic 37700 * 0.20 = 7540; higher 87440 * 0.40 = 34976;
    // additional (131430 - 125140) * 0.45 = 2830.50.
    expect(tax.annualWithdrawal).toBe("144000.00")
    expect(tax.personalAllowanceLeft).toBe("12570.00")
    expect(tax.taxable).toBe("131430.00")
    expect(tax.tax).toBe("45346.50")
    expect(tax.effectiveRate).toBeCloseTo(45346.5 / 144000, 10)
  })

  it("prices a withdrawal that spans only the PA and the basic band", () => {
    const result = buildForecast(
      inputs({ startingPot: "500000.00", monthlyWithdrawal: "5000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    const tax = result.withdrawalTax!
    // Annual 60000, taxable 47430: basic 37700 * 0.20 = 7540,
    // higher 9730 * 0.40 = 3892.
    expect(tax.taxable).toBe("47430.00")
    expect(tax.tax).toBe("11432.00")
  })

  it("lets the state pension consume the personal allowance first", () => {
    const withPension = buildForecast(
      inputs({ startingPot: "500000.00", monthlyWithdrawal: "5000.00", statePensionPerYear: "12570.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    const tax = withPension.withdrawalTax!
    // PA fully consumed by the pension: the whole 60000 is taxable.
    // basic 37700 * 0.20 = 7540, higher 22300 * 0.40 = 8920.
    expect(tax.personalAllowanceLeft).toBe("0.00")
    expect(tax.taxable).toBe("60000.00")
    expect(tax.tax).toBe("16460.00")

    // Without the pension the same withdrawal taxes at 11432.00 (above).
    const without = buildForecast(
      inputs({ startingPot: "500000.00", monthlyWithdrawal: "5000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    expect(without.withdrawalTax!.tax).toBe("11432.00")
  })

  it("prices a state pension larger than the allowance without taxing the pension itself", () => {
    const result = buildForecast(
      inputs({ startingPot: "500000.00", monthlyWithdrawal: "2000.00", statePensionPerYear: "15000.00" }),
      { lumpSumAllowance: LSA, bands: BANDS },
    )
    const tax = result.withdrawalTax!
    expect(tax.personalAllowanceLeft).toBe("0.00")
    // Annual 24000 all taxable: 24000 * 0.20 = 4800.
    expect(tax.tax).toBe("4800.00")
  })

  it("is null when no withdrawal is modelled or the bands are unavailable", () => {
    const noWithdrawal = buildForecast(inputs({ startingPot: "10000.00" }), {
      lumpSumAllowance: LSA,
      bands: BANDS,
    })
    expect(noWithdrawal.withdrawalTax).toBeNull()

    const noBands = buildForecast(
      inputs({ startingPot: "10000.00", monthlyWithdrawal: "1000.00" }),
      { lumpSumAllowance: LSA, bands: null },
    )
    expect(noBands.withdrawalTax).toBeNull()
  })
})