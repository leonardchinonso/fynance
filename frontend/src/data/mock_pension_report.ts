// Synthetic pension-report fixture for mock mode (plan 33). Every figure is
// invented; this repository is public and no real contribution or statement
// amounts appear here. The fixture is internally consistent with the forecast
// defaults: the current year's month list yields a 1000.00 monthly-contribution
// default whatever month the app runs in (see `defaultContribution` in
// pages/reports/pension/forecast.ts), and the pot is the profile's mock pension
// holdings, so the default starting pot matches the Portfolio page.

import { addMonths, format, parseISO, startOfMonth } from "date-fns"
import { ukTaxYearForDate, ukTaxYearToDates } from "@/api/cgt_filter_params"
import type { ExcludedTransfers } from "@/bindings/ExcludedTransfers"
import type { MonthAmount } from "@/bindings/MonthAmount"
import type { PensionReport } from "@/bindings/PensionReport"
import type { PensionYearReport } from "@/bindings/PensionYearReport"
import type { PotAccount } from "@/bindings/PotAccount"
import type { PotFigures } from "@/bindings/PotFigures"
import type { TaxConfigEntry } from "@/bindings/TaxConfigEntry"
import { fromCents, toCents } from "@/lib/money"
import { MOCK_ACCOUNTS } from "./mock_accounts"
import { MOCK_HOLDINGS } from "./mock_holdings"

// The seeded statutory figures this app ships (public constants, not user
// data): annual allowance 60000 from 2023-24, lump-sum allowance 268275.
const ALLOWANCE = "60000.00"
const LUMP_SUM_ALLOWANCE = "268275.00"

/** The tax year `back` years before `taxYear`, e.g. ("2026-27", 1) = "2025-26". */
function taxYearBack(taxYear: string, back: number): string {
  const startYear = Number(taxYear.slice(0, 4)) - back
  return `${startYear}-${String((startYear + 1) % 100).padStart(2, "0")}`
}

/**
 * The current year's month list: the start of the tax year through the current
 * month, oldest first. Mirrors the backend, which fills months with no
 * contribution as zeros so export gaps show as gaps.
 */
function currentYearMonths(currentTaxYear: string, today: Date): MonthAmount[] {
  const [start] = ukTaxYearToDates(currentTaxYear)
  const first = parseISO(`${start.slice(0, 7)}-01`)
  const last = startOfMonth(today)
  const months: MonthAmount[] = []
  for (let d = first; d <= last; d = addMonths(d, 1)) {
    months.push({ month: format(d, "yyyy-MM"), amount: "1000.00" })
  }
  // The second month is the fixture's paused month: zero input, and it carries
  // the excluded transfer-in below.
  if (months.length > 1) months[1].amount = "0"
  return months
}

/** A full tax year's months (April to March), all with data. */
function fullYearMonths(taxYear: string, monthlyAmount: string): MonthAmount[] {
  const [start] = ukTaxYearToDates(taxYear)
  const first = parseISO(`${start.slice(0, 7)}-01`)
  return Array.from({ length: 12 }, (_, i) => ({
    month: format(addMonths(first, i), "yyyy-MM"),
    amount: monthlyAmount,
  }))
}

/** The unused allowance behind a generated previous year: max(0, allowance - input). */
function unusedFor(monthlyC: number): string {
  return fromCents(Math.max(0, toCents(ALLOWANCE) - monthlyC * 12))
}

/** The profile's pension accounts with their latest mock holdings balances. */
function mockPot(profileId: string): PotFigures | null {
  const accounts: PotAccount[] = MOCK_ACCOUNTS
    .filter((a) => a.type === "pension" && a.profile_ids.includes(profileId))
    .map((a) => {
      const rows = MOCK_HOLDINGS.filter((h) => h.account_id === a.id)
      return {
        account_id: a.id,
        name: a.name,
        value: rows.length > 0 ? fromCents(rows.reduce((sum, h) => sum + toCents(h.value), 0)) : null,
        currency: a.currency,
      }
    })
  if (accounts.length === 0) return null
  const values = accounts.map((a) => a.value).filter((v): v is string => v != null)
  if (values.length === 0) return { value: null, as_of: null, accounts }
  const asOf = MOCK_HOLDINGS
    .filter((h) => accounts.some((a) => a.account_id === h.account_id))
    .map((h) => h.as_of)
    .sort()[0]
  return {
    value: fromCents(values.reduce((sum, v) => sum + toCents(v), 0)),
    as_of: asOf ?? null,
    accounts,
  }
}

/**
 * The whole mock report for one profile. Works for any profile id: an unknown
 * profile simply has no pension accounts, so `pot` comes back null.
 */
export function mockPensionReport(profileId: string): PensionReport {
  const today = new Date()
  const current = ukTaxYearForDate(today)
  const months = currentYearMonths(current, today)
  const inputC = months.reduce((sum, m) => sum + toCents(m.amount), 0)

  // The three previous years: a flat monthly figure for all twelve months.
  const previous = [
    { offset: 1, monthlyC: 200000, threshold: "150000.00" },
    { offset: 2, monthlyC: 100000, threshold: "140000.00" },
    { offset: 3, monthlyC: 300000, threshold: "130000.00" },
  ]

  // The unused allowance derived from those generated years, keyed by tax
  // year, so the carry-forward lists follow the fixture instead of a
  // calendar-keyed table that goes stale as the app's clock moves. Years the
  // fixture does not generate have no parameters behind them, so their
  // carry-forward entry comes back null: the signal the backend uses for
  // "cannot be computed".
  const unusedByYear = new Map(
    previous.map((p): [string, string] => [taxYearBack(current, p.offset), unusedFor(p.monthlyC)]),
  )
  const sourcesFor = (taxYear: string): { tax_year: string; unused: string | null }[] =>
    [3, 2, 1].map((back) => {
      const year = taxYearBack(taxYear, back)
      return { tax_year: year, unused: unusedByYear.get(year) ?? null }
    })

  // Income figures the taper was assessed against. All below the 200000 /
  // 260000 thresholds, so the fixture never tapers; adjusted is the threshold
  // plus the year's input, the shape the liability computation produces.
  const yearOf = (taxYear: string, totalC: number, monthList: MonthAmount[], threshold: string): PensionYearReport => {
    const allowanceC = toCents(ALLOWANCE)
    const sources = sourcesFor(taxYear)
    return {
      tax_year: taxYear,
      allowance: ALLOWANCE,
      tapered_allowance: ALLOWANCE,
      taper: {
        applies: false,
        threshold_income: threshold,
        adjusted_income: fromCents(toCents(threshold) + totalC),
        income_source: "liability",
        reduction: "0",
      },
      // The employee figure splits the total for display and is never added to
      // it (plan 33 D3); the fixture splits evenly, so employer is the rest.
      input: {
        total: fromCents(totalC),
        employee: fromCents(Math.floor(totalC / 2)),
        employer: fromCents(totalC - Math.floor(totalC / 2)),
        months: monthList,
      },
      unused: fromCents(Math.max(0, allowanceC - totalC)),
      carry_forward_from: sources,
      carry_forward_available: fromCents(
        sources.reduce((sum, s) => sum + (s.unused != null ? toCents(s.unused) : 0), 0),
      ),
    }
  }

  const years = [
    yearOf(current, inputC, months, "150000.00"),
    ...previous.map((p) => {
      const taxYear = taxYearBack(current, p.offset)
      return yearOf(taxYear, p.monthlyC * 12, fullYearMonths(taxYear, fromCents(p.monthlyC)), p.threshold)
    }),
  ]

  const zeroMonths = months.filter((m) => toCents(m.amount) === 0).map((m) => m.month)
  const excluded: ExcludedTransfers =
    zeroMonths.length > 0
      ? {
          // The paused month's transfer-in: excluded from input, listed so the
          // exclusion is visible rather than silent.
          total: "25000.00",
          rows: [{ date: `${zeroMonths[0]}-15`, amount: "25000.00", note: "TRANSFER-IN from a previous arrangement" }],
        }
      : { total: "0.00", rows: [] }

  const warnings =
    zeroMonths.length > 0 && inputC > 0
      ? [`no contribution recorded in ${current} for ${zeroMonths.join(", ")}; shown as zero months`]
      : []

  const currentYear = years[0]
  const carryForwardC = toCents(currentYear.carry_forward_available)
  return {
    profile_id: profileId,
    currency: "GBP",
    current_tax_year: current,
    generated_at: today.toISOString().slice(0, 19),
    lump_sum_allowance: LUMP_SUM_ALLOWANCE,
    pot: mockPot(profileId),
    years,
    available_now: {
      this_year_unused: currentYear.unused,
      carry_forward: currentYear.carry_forward_available,
      total: fromCents(Math.max(0, toCents(ALLOWANCE) + carryForwardC - inputC)),
    },
    excluded_transfers: excluded,
    warnings,
  }
}

/**
 * Synthetic `kind = 'income'` tax_config entries: a copy of the seeded
 * statutory figures for any year, enough for the forecast's withdrawal tax.
 */
export function mockIncomeTaxConfig(taxYear: string): TaxConfigEntry[] {
  const [validFrom, validTo] = ukTaxYearToDates(taxYear)
  const entry = (rateKind: string, fields: { amount?: string; rate?: string }): TaxConfigEntry => ({
    tax_year: taxYear,
    kind: "income",
    rate_kind: rateKind,
    valid_from: validFrom,
    valid_to: validTo,
    amount: fields.amount ?? null,
    rate: fields.rate ?? null,
    updated_at: null,
  })
  return [
    entry("personal_allowance", { amount: "12570.00" }),
    entry("basic_rate_limit", { amount: "37700.00" }),
    entry("higher_rate_limit", { amount: "125140.00" }),
    entry("basic_rate", { rate: "0.20" }),
    entry("higher_rate", { rate: "0.40" }),
    entry("additional_rate", { rate: "0.45" }),
  ]
}