import { ukTaxYearToDates } from "@/api/cgt_filter_params"

const TAX_YEAR_SHAPE = /^\d{4}-\d{2}$/

/**
 * The tax year a `?year=` value selects. Any well-formed `YYYY-YY` year is kept,
 * even one missing from the page's year options: those are built from loaded
 * records and are empty on first render, so checking them would drop valid links.
 */
export function resolveTaxYear(raw: string | null, currentTaxYear: string): string {
  if (raw === null || !TAX_YEAR_SHAPE.test(raw)) return currentTaxYear
  try {
    ukTaxYearToDates(raw)
    return raw
  } catch {
    return currentTaxYear
  }
}

/** The `?year=` value to write for a tax year; `undefined` (param dropped) for the current year. */
export function serializeTaxYear(taxYear: string, currentTaxYear: string): string | undefined {
  return taxYear === currentTaxYear ? undefined : taxYear
}
