import { format, isValid, parse } from "date-fns"
import type { CgtPeriod } from "@/api/service"
import { previousUkTaxYearForDate, ukTaxYearToDates } from "@/api/cgt_filter_params"
import type { CgtBandSelection } from "./band_headroom"

export const CUSTOM_RANGE = "custom-range"
export const AS_AT = "as-at"

type ParamGetter = (key: string) => string

/** The period the filter form opens on when the URL names none. */
export function defaultCgtPeriod(today: Date = new Date()): CgtPeriod {
  return { kind: "tax-year", taxYear: previousUkTaxYearForDate(today) }
}

function isIsoDate(raw: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(raw)) return false
  const date = parse(raw, "yyyy-MM-dd", new Date(0))
  return isValid(date) && format(date, "yyyy-MM-dd") === raw
}

function isTaxYear(raw: string): boolean {
  if (!/^\d{4}-\d{2}$/.test(raw)) return false
  try {
    ukTaxYearToDates(raw)
    return true
  } catch {
    return false
  }
}

/**
 * Reads `period` (`YYYY-YY`, `custom` or `as-at`), `start` and `end`. Anything
 * malformed or incomplete falls back to the default period, never to a partial one.
 */
export function parseCgtPeriod(get: ParamGetter, today: Date = new Date()): CgtPeriod {
  const raw = get("period")
  const start = get("start")
  const end = get("end")
  if (raw === "custom" && isIsoDate(start) && isIsoDate(end)) {
    return { kind: "range", startDate: start, endDate: end }
  }
  if (raw === AS_AT && isIsoDate(end)) return { kind: "as-at", asAt: end }
  if (isTaxYear(raw)) return { kind: "tax-year", taxYear: raw }
  return defaultCgtPeriod(today)
}

/** URL updates for `period`, `start` and `end`; the default period and unused bounds are cleared. */
export function cgtPeriodParams(
  period: CgtPeriod,
  today: Date = new Date(),
): Record<"period" | "start" | "end", string | null> {
  switch (period.kind) {
    case "tax-year": {
      const isDefault = period.taxYear === previousUkTaxYearForDate(today)
      return { period: isDefault ? null : period.taxYear, start: null, end: null }
    }
    case "range":
      return { period: "custom", start: period.startDate, end: period.endDate }
    case "as-at":
      return { period: AS_AT, start: null, end: period.asAt }
  }
}

/** `band` is `null` when absent: an untouched selector must stay distinguishable from an explicit "higher". */
export function parseCgtBand(raw: string): CgtBandSelection | null {
  return raw === "basic" || raw === "higher" ? raw : null
}

/** The period dropdown value for a period: a tax-year slug, `custom-range` or `as-at`. */
export function presetOfPeriod(period: CgtPeriod): string {
  if (period.kind === "tax-year") return period.taxYear
  return period.kind === "range" ? CUSTOM_RANGE : AS_AT
}

/** The period a dropdown pick selects, keeping the dates the current period spans. */
export function periodForPreset(preset: string, current: CgtPeriod): CgtPeriod {
  const [start, end] = windowOf(current)
  if (preset === CUSTOM_RANGE) return { kind: "range", startDate: start, endDate: end }
  if (preset === AS_AT) return { kind: "as-at", asAt: end }
  return { kind: "tax-year", taxYear: preset }
}

function windowOf(period: CgtPeriod): [string, string] {
  switch (period.kind) {
    case "tax-year":
      return ukTaxYearToDates(period.taxYear)
    case "range":
      return [period.startDate, period.endDate]
    case "as-at":
      return [period.asAt, period.asAt]
  }
}
