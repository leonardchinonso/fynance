// Pure forecast maths for the pension report (plan 33 D9/D12). No fetches and
// no tax-shaped constants here: the withdrawal bands come from `tax_config`
// via `bandsFromConfig`, and the only hard-coded number is the drawdown month
// cap that keeps the chart bounded. Money is decimal strings at the boundary
// and integer cents inside; compounding rounds to the cent each month because
// the forecast is an illustration, not ledger arithmetic.
//
// Model: the retirement marker sits at (retirementAge - currentAge) × 12
// months when a current age is given, else at the contribution horizon
// (month `horizonMonths`). Contributions run to min(horizon, marker); the
// pot then grows untouched to the marker, takes its tax-free cash there, and
// drawdown runs from what remains until the pot reaches zero. The monthly
// rate is (1 + r)^(1/12) - 1, so 12 months compound to the annual rate.
//
// Withdrawal tax follows the liability engine's band convention: the personal
// allowance comes off first, then the basic band is `basic_rate_limit` wide,
// then higher up to `higher_rate_limit`, then additional (see
// backend/src/liability/compute.rs `stack_income`). The state pension consumes
// the personal allowance before withdrawals get any of it; its own tax is not
// modelled (plan 33 D12).

import type { MonthAmount } from "@/bindings/MonthAmount"
import type { TaxConfigEntry } from "@/bindings/TaxConfigEntry"
import { fromCents, toCents } from "@/lib/money"

/** Income tax bands for withdrawal tax, decimal strings from `tax_config`. */
export interface IncomeTaxBands {
  personalAllowance: string
  basicRateLimit: string
  higherRateLimit: string
  basicRate: string
  higherRate: string
  additionalRate: string
}

/** How many drawdown months the series runs at most when the pot never empties. */
export const MAX_DRAWDOWN_MONTHS = 600

export interface ForecastInputs {
  /** Starting pot, decimal string. */
  startingPot: string
  /** Monthly contribution during accumulation, decimal string. */
  monthlyContribution: string
  /** Months of contributions; also the retirement marker when no ages are given. */
  horizonMonths: number
  /** Real (after-inflation) annual return, percent. */
  realReturnPct: number
  /** Monthly withdrawal during drawdown, decimal string. 0 switches drawdown off. */
  monthlyWithdrawal: string
  /** State pension per year, decimal string. 0 switches it off. */
  statePensionPerYear: string
  /** Current age in years. With `retirementAge` it places the marker at
   *  (retirementAge - currentAge) × 12 months; unset, the marker stays at
   *  the horizon and no age claim is made about it. */
  currentAge?: number | null
  /** Age at the retirement marker; used only with `currentAge`. */
  retirementAge?: number | null
}

export interface ForecastPoint {
  /** Months from today; 0 is the starting pot. */
  month: number
  /** Pot in pounds, for charting. */
  pot: number
}

export interface RetirementSummary {
  month: number
  potBeforeTaxFreeCash: string
  /** min(25% of the pot, the lump-sum allowance when one is configured). */
  taxFreeCash: string
  potAfterTaxFreeCash: string
  /** True when the lump-sum allowance capped the 25% figure. */
  cappedByAllowance: boolean
}

export interface WithdrawalTax {
  annualWithdrawal: string
  statePension: string
  /** Personal allowance left for withdrawals after the state pension used it. */
  personalAllowanceLeft: string
  taxable: string
  tax: string
  /** Tax as a fraction of the annual withdrawal; null when nothing is withdrawn. */
  effectiveRate: number | null
}

export interface ForecastResult {
  points: ForecastPoint[]
  retirement: RetirementSummary
  /** Null when no withdrawal is modelled or the bands are unavailable. */
  withdrawalTax: WithdrawalTax | null
  /** First drawdown month the pot hit zero; null when it never does. */
  depletedMonth: number | null
  /** True when the drawdown window ended on the month cap, not on depletion. */
  drawdownCapped: boolean
}

/**
 * Pull the six `kind = 'income'` keys the withdrawal tax needs out of a
 * `GET /api/tax-config` entry list. Latest `valid_from` wins, mirroring the
 * backend's resolve pattern. Null when any key is missing: a partial band set
 * would silently misprice the withdrawal, so the page shows "bands not
 * available" instead.
 */
export function bandsFromConfig(entries: TaxConfigEntry[]): IncomeTaxBands | null {
  const pick = (rateKind: string): string | null => {
    let best: TaxConfigEntry | null = null
    for (const e of entries) {
      if (e.kind !== "income" || e.rate_kind !== rateKind) continue
      if (!best || e.valid_from > best.valid_from) best = e
    }
    return best ? (best.amount ?? best.rate) : null
  }
  const bands: IncomeTaxBands | Record<keyof IncomeTaxBands, string | null> = {
    personalAllowance: pick("personal_allowance"),
    basicRateLimit: pick("basic_rate_limit"),
    higherRateLimit: pick("higher_rate_limit"),
    basicRate: pick("basic_rate"),
    higherRate: pick("higher_rate"),
    additionalRate: pick("additional_rate"),
  }
  for (const value of Object.values(bands)) {
    if (value == null) return null
  }
  return bands as IncomeTaxBands
}

/**
 * The default monthly contribution (plan 33 D11): the average of the last six
 * months of the current year that have data, so paused months do not drag it
 * to zero. With fewer than three months of data the most recent month with
 * data is used; with none, the default is zero. `basis` tells the page which
 * default was used so it can say so.
 */
export function defaultContribution(
  months: MonthAmount[],
): { value: string; basis: "six-month average" | "latest month" | "no data" } {
  const withData = months.filter((m) => toCents(m.amount) > 0)
  if (withData.length === 0) return { value: "0", basis: "no data" }
  if (withData.length < 3) {
    return { value: withData[withData.length - 1].amount, basis: "latest month" }
  }
  const lastSix = withData.slice(-6)
  const cents = lastSix.reduce((sum, m) => sum + toCents(m.amount), 0)
  return { value: fromCents(Math.round(cents / lastSix.length)), basis: "six-month average" }
}

/** "120" months as "10y 0m" for the horizon input's companion label. */
export function formatYearsMonths(months: number): string {
  return `${Math.floor(months / 12)}y ${months % 12}m`
}

/**
 * The whole forecast: the monthly pot series, the retirement figures at the
 * marker, and the first year's withdrawal tax. `lumpSumAllowance` null means
 * the year has no pension parameters, so the 25% figure is uncapped; `bands`
 * null means the withdrawal tax cannot be priced.
 */
export function buildForecast(
  inputs: ForecastInputs,
  opts: { lumpSumAllowance: string | null; bands: IncomeTaxBands | null },
): ForecastResult {
  const horizon = Math.max(0, Math.floor(inputs.horizonMonths))
  const monthlyRate = Math.pow(1 + inputs.realReturnPct / 100, 1 / 12) - 1
  const grow = (cents: number) => Math.round(cents * (1 + monthlyRate))

  const startC = toCents(inputs.startingPot)
  const contribC = toCents(inputs.monthlyContribution)
  const withdrawC = toCents(inputs.monthlyWithdrawal)

  const retirementMonth =
    inputs.currentAge != null && inputs.retirementAge != null
      ? Math.max(0, Math.floor((inputs.retirementAge - inputs.currentAge) * 12))
      : horizon
  const contributionMonths = Math.min(horizon, retirementMonth)

  const pointsC: number[] = [startC]
  let potC = startC
  for (let m = 0; m < contributionMonths; m++) {
    potC = grow(potC) + contribC
    pointsC.push(potC)
  }
  // Past the contribution horizon but before the marker: the pot keeps
  // growing, it just stops taking contributions.
  for (let m = contributionMonths; m < retirementMonth; m++) {
    potC = grow(potC)
    pointsC.push(potC)
  }

  // The tax-free cash comes out at the marker, so drawdown runs from what
  // remains of the pot (plan 33 D12), not from the full pot.
  const retirementPotC = pointsC[retirementMonth]
  const quarterC = Math.floor(retirementPotC / 4)
  const lsaC = opts.lumpSumAllowance != null ? toCents(opts.lumpSumAllowance) : Number.POSITIVE_INFINITY
  const taxFreeC = Math.min(quarterC, lsaC)
  potC = retirementPotC - taxFreeC

  let depletedMonth: number | null = null
  let drawdownCapped = false
  if (withdrawC > 0) {
    for (let m = retirementMonth + 1; m <= retirementMonth + MAX_DRAWDOWN_MONTHS; m++) {
      potC = grow(potC) - withdrawC
      if (potC <= 0) {
        // Push the zero so the chart shows the pot actually reaching it.
        pointsC.push(0)
        potC = 0
        depletedMonth = m
        break
      }
      pointsC.push(potC)
    }
    if (depletedMonth == null) drawdownCapped = true
  }

  const retirement: RetirementSummary = {
    month: retirementMonth,
    potBeforeTaxFreeCash: fromCents(retirementPotC),
    taxFreeCash: fromCents(taxFreeC),
    potAfterTaxFreeCash: fromCents(retirementPotC - taxFreeC),
    cappedByAllowance: lsaC < quarterC,
  }

  const points: ForecastPoint[] = pointsC.map((cents, month) => ({ month, pot: cents / 100 }))

  return {
    points,
    retirement,
    withdrawalTax:
      opts.bands != null && withdrawC > 0
        ? withdrawalTaxOnBands(inputs, opts.bands)
        : null,
    depletedMonth,
    drawdownCapped,
  }
}

/**
 * First-year withdrawal tax against the fetched bands (plan 33 D12): the
 * state pension consumes the personal allowance first, the rest of the annual
 * withdrawal is sliced basic / higher / additional at the configured rates,
 * each slice rounded to the cent like the liability engine's slices.
 */
function withdrawalTaxOnBands(inputs: ForecastInputs, bands: IncomeTaxBands): WithdrawalTax {
  const annualC = toCents(inputs.monthlyWithdrawal) * 12
  const pensionC = toCents(inputs.statePensionPerYear)
  const paLeftC = Math.max(0, toCents(bands.personalAllowance) - pensionC)
  const taxableC = Math.max(0, annualC - paLeftC)

  const basicLimitC = toCents(bands.basicRateLimit)
  const higherLimitC = toCents(bands.higherRateLimit)
  const basicC = Math.min(taxableC, basicLimitC)
  const higherC = Math.max(0, Math.min(taxableC, higherLimitC) - basicLimitC)
  const additionalC = Math.max(0, taxableC - higherLimitC)

  const taxC =
    Math.round(basicC * Number(bands.basicRate)) +
    Math.round(higherC * Number(bands.higherRate)) +
    Math.round(additionalC * Number(bands.additionalRate))

  return {
    annualWithdrawal: fromCents(annualC),
    statePension: fromCents(pensionC),
    personalAllowanceLeft: fromCents(paLeftC),
    taxable: fromCents(taxableC),
    tax: fromCents(taxC),
    effectiveRate: annualC > 0 ? taxC / annualC : null,
  }
}