import type { LiabilityOutcome } from "@/bindings/LiabilityOutcome"
import type { LiabilityTreatment } from "@/bindings/LiabilityTreatment"
import type { SliceBand } from "@/bindings/SliceBand"
import type { SliceIncomeType } from "@/bindings/SliceIncomeType"
import { absMoney } from "@/lib/money"

export const BAND_LABEL: Record<SliceBand, string> = {
  starting: "Starting rate for savings",
  personal_savings: "Personal savings allowance",
  dividend_allowance: "Dividend allowance",
  basic: "Basic rate",
  higher: "Higher rate",
  additional: "Additional rate",
}

export const INCOME_TYPE_LABEL: Record<SliceIncomeType, string> = {
  non_savings: "Earnings and other",
  savings: "Savings",
  dividends: "Dividends",
}

export const TREATMENT_LABEL: Record<LiabilityTreatment, string> = {
  non_savings: "Earnings and other",
  savings: "Savings",
  dividends: "Dividends",
  relief: "Relief",
  excluded: "Excluded",
  info: "Information only",
}

/** Sort position: taxable rows first, then reliefs, excluded, information. */
const TREATMENT_ORDER: LiabilityTreatment[] = ["non_savings", "savings", "dividends", "relief", "excluded", "info"]

export function treatmentRank(t: LiabilityTreatment): number {
  return TREATMENT_ORDER.indexOf(t)
}

/** "0.20" becomes "20%", "0.0875" becomes "8.75%". Digit shifting, so no float rounding. */
export function ratePercent(rate: string): string {
  const [whole, frac = ""] = rate.split(".")
  const padded = frac.padEnd(2, "0")
  const intPart = `${whole}${padded.slice(0, 2)}`.replace(/^0+(?=\d)/, "")
  const decimals = padded.slice(2).replace(/0+$/, "")
  return `${intPart}${decimals ? `.${decimals}` : ""}%`
}

export function balanceLabel(outcome: LiabilityOutcome): string {
  if (outcome === "due") return "Balance due"
  if (outcome === "refund") return "Refund"
  return "Nothing to pay"
}

/** Step label as printed: deductions are prefixed so a positive amount reads as a subtraction. */
export function stepLabel(s: { kind: string; label: string }): string {
  return s.kind === "deduction" && !/^less\b/i.test(s.label) ? `Less: ${s.label}` : s.label
}

export const EARLIER_YEARS_KEY = "earlier_years_underpaid_in_code"

/** Only the earlier-years line is printed unsigned, because its "Less: ..." label already says subtract. */
export function paidLineAmount(line: { key: string; amount: string }): string {
  return line.key === EARLIER_YEARS_KEY ? absMoney(line.amount) : line.amount
}

export const ROUNDING_NOTE =
  "Each band is rounded to the penny, while HMRC rounds return entries to whole pounds, so the result can differ from an HMRC calculation by pennies to a few pounds."

export const SCOPE_NOTE =
  "England, Wales and Northern Ireland rates only. Not covered: benefits in kind (P11D), property income, relief-at-source pension contributions, marriage allowance, blind person's allowance, High Income Child Benefit Charge, foreign tax credit relief and Gift Aid carry-back. PAYE from payslips may include amounts collected for earlier years through the tax code: enter that amount under \"Underpaid tax for earlier years included in your tax code\" on the Tax page."
