import type { LiabilityItem } from "@/bindings/LiabilityItem"
import type { TaxLiability } from "@/bindings/TaxLiability"
import { absMoney, subMoney, sumMoney, toCents } from "@/lib/money"
import { BAND_LABEL, INCOME_TYPE_LABEL, ratePercent } from "../liability_format"
import { fmt } from "./pdf_format"

const PAYMENTS_ON_ACCOUNT_KEY = "payments_on_account_paid"

export interface SummaryAmountRow {
  label: string
  /** Formatted amount, or null when the figure is not recorded. */
  amount: string | null
}

export interface SummaryBandRow {
  label: string
  amount: string
  rate: string
  tax: string
}

export interface TaxSummaryPack {
  title: string
  profileName: string
  period: string
  income: SummaryAmountRow[]
  totalIncome: string
  bands: SummaryBandRow[]
  incomeTaxCharged: string
  taxDeducted: string
  incomeTaxSettlement: SummaryAmountRow
  class4: string | null
  capitalGains: { kind: "computed"; taxableGain: string; tax: string } | { kind: "none" | "unavailable"; text: string }
  paymentsOnAccount: string | null
  final: { label: string; amount: string; dueBy: string | null }
  footnote: string
}

function sumItems(items: LiabilityItem[], match: (i: LiabilityItem) => boolean): { present: boolean; total: string } {
  const matched = items.filter(match)
  return { present: matched.length > 0, total: sumMoney(matched.map((i) => i.amount)) }
}

function finalLabel(l: TaxLiability): string {
  if (l.outcome === "nil") return "Nothing to pay"
  const taxes = l.class4 ? "Income Tax, Class 4 National Insurance and Capital Gains Tax" : "Income and Capital Gains Tax"
  return l.outcome === "refund" ? `${taxes} overpaid, refund due` : `${taxes} due`
}

function settlementRow(l: TaxLiability, deducted: string): SummaryAmountRow {
  const gap = subMoney(l.income_tax, deducted)
  const cents = toCents(gap)
  if (cents > 0) return { label: "Income tax underpaid", amount: fmt(gap, l.currency) }
  if (cents < 0) return { label: "Income tax overpaid", amount: fmt(absMoney(gap), l.currency) }
  return { label: "Income tax paid in full", amount: null }
}

function capitalGains(l: TaxLiability): TaxSummaryPack["capitalGains"] {
  const { cgt, currency } = l
  if (cgt.status === "none") return { kind: "none", text: "No chargeable gains" }
  if (cgt.status === "unavailable" || !cgt.computation) {
    return { kind: "unavailable", text: "Capital gains tax could not be calculated" }
  }
  return { kind: "computed", taxableGain: fmt(cgt.computation.taxable_gain, currency), tax: fmt(cgt.tax, currency) }
}

/**
 * The liability laid out like an HMRC tax calculation summary. Every figure is
 * the backend's; the only sums are the presentational ones (income by type,
 * tax deducted, tax underpaid or overpaid), done in whole cents.
 */
export function buildTaxSummary(l: TaxLiability, profileName: string): TaxSummaryPack {
  const c = l.currency
  const pay = sumItems(l.items, (i) => i.source === "employment" && i.treatment === "non_savings")
  const selfEmployment = sumItems(l.items, (i) => i.source === "self_employment" && i.treatment === "non_savings")
  const interest = sumItems(l.items, (i) => i.treatment === "savings")
  const dividends = sumItems(l.items, (i) => i.treatment === "dividends")
  const deducted = sumMoney(l.tax_paid.filter((p) => p.key !== PAYMENTS_ON_ACCOUNT_KEY).map((p) => p.amount))
  const onAccount = l.tax_paid.find((p) => p.key === PAYMENTS_ON_ACCOUNT_KEY)

  const income: SummaryAmountRow[] = [{ label: "Pay from employment", amount: fmt(pay.total, c) }]
  if (selfEmployment.present) {
    income.push({ label: "Profit from self-employment", amount: fmt(selfEmployment.total, c) })
  }
  income.push(
    { label: "UK interest", amount: fmt(interest.total, c) },
    { label: "Foreign interest", amount: null },
    { label: "Dividends", amount: fmt(dividends.total, c) },
  )

  const warnings = l.warnings.length > 0 ? " See the full calculation for warnings." : ""
  return {
    title: `Tax calculation summary ${l.tax_year}`,
    profileName,
    period: `${l.start_date} to ${l.end_date}`,
    income,
    totalIncome: fmt(l.totals.total_income, c),
    bands: l.slices
      .filter((s) => toCents(s.amount) > 0)
      .map((s) => ({
        label: `${INCOME_TYPE_LABEL[s.income_type]}, ${BAND_LABEL[s.band]}`,
        amount: fmt(s.amount, c),
        rate: ratePercent(s.rate),
        tax: fmt(s.tax, c),
      })),
    incomeTaxCharged: fmt(l.income_tax, c),
    taxDeducted: fmt(deducted, c),
    incomeTaxSettlement: settlementRow(l, deducted),
    class4: l.class4 ? fmt(l.class4.total, c) : null,
    capitalGains: capitalGains(l),
    paymentsOnAccount: onAccount ? fmt(onAccount.amount, c) : null,
    final: {
      label: finalLabel(l),
      amount: fmt(l.outcome === "refund" ? absMoney(l.balance) : l.balance, c),
      dueBy: l.outcome === "due" ? (l.balance_due_by ?? null) : null,
    },
    footnote: `Worked out by Fynance at England, Wales and Northern Ireland rates. Interest is shown as UK interest. Not an HMRC document.${warnings}`,
  }
}
