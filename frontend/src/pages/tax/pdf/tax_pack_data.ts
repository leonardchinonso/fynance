import type { CapitalGainsResponse } from "@/bindings/CapitalGainsResponse"
import type { CgtSummary } from "@/bindings/CgtSummary"
import type { EmploymentSourceSummary } from "@/bindings/EmploymentSourceSummary"
import type { IncomeCheckStatus } from "@/bindings/IncomeCheckStatus"
import type { IncomeLineType } from "@/bindings/IncomeLineType"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { IncomeSource } from "@/bindings/IncomeSource"
import type { InterestAccountTotal } from "@/bindings/InterestAccountTotal"
import type { LineTypeInfo } from "@/bindings/LineTypeInfo"
import type { RsuLinkStatus } from "@/bindings/RsuLinkStatus"
import type { RsuVestSummary } from "@/bindings/RsuVestSummary"
import type { SelfEmploymentSummary } from "@/bindings/SelfEmploymentSummary"
import type { TaxLiability } from "@/bindings/TaxLiability"
import type { TaxYearSummary } from "@/bindings/TaxYearSummary"
import { absMoney, isPositiveMoney, sumMoney } from "@/lib/money"
import {
  columnTotals, missingMonths, recordCell, recordMonth, sortRecords, visibleColumns,
} from "../tax_helpers"
import {
  BAND_LABEL, INCOME_TYPE_LABEL, ROUNDING_NOTE, SCOPE_NOTE, TREATMENT_LABEL, balanceLabel, paidLineAmount, ratePercent, stepLabel, treatmentRank,
} from "../liability_format"
import { fmt } from "./pdf_format"

export interface ReadinessLine {
  label: string
  detail: string
  ok: boolean
}

export interface PayslipRow {
  label: string
  cells: (string | null)[]
}

export interface P60Pack {
  status: IncomeCheckStatus
  pay: string
  tax: string
  payDifference: string
  taxDifference: string
}

export interface RsuVestLine {
  month: string
  vestValue: string
  eventValue: string | null
  status: RsuLinkStatus
}

export interface EmployerPack {
  sourceId: string
  name: string
  payeReference: string | null
  currency: string
  boxPay: string
  boxTax: string
  studentLoan: string | null
  p60: P60Pack | null
  columns: { lineType: IncomeLineType; label: string }[]
  rows: PayslipRow[]
  totals: (string | null)[]
  bankLinked: { linked: number; total: number }
  rsu: RsuVestLine[]
}

export interface SelfEmploymentPack {
  name: string
  monthsWithSales: number
  turnover: string
  totalExpenses: string
  netProfit: string
}

export interface CgtPack {
  summary: CgtSummary
  disposalCount: number
}

export interface ComputationPack {
  items: { label: string; treatment: string; amount: string; excluded: boolean; note: string | null }[]
  steps: { label: string; amount: string | null; kind: TaxLiability["steps"][number]["kind"]; detail: string | null }[]
  slices: { income: string; band: string; amount: string; rate: string; tax: string }[]
  cgtLine: string
  taxPaid: { label: string; amount: string }[]
  totalPaid: string
  balance: { label: string; amount: string; dueBy: string | null }
  paymentsOnAccountLine: string
  studentLoanLine: string | null
  warnings: string[]
  notes: string[]
}

export interface TaxPack {
  profileName: string
  taxYear: string
  startDate: string
  endDate: string
  generatedAt: string
  currency: string
  readiness: ReadinessLine[]
  employers: EmployerPack[]
  selfEmployment: SelfEmploymentPack[]
  interest: { accounts: InterestAccountTotal[]; taxableTotal: string; nonTaxableTotal: string }
  donations: { giftAid: string; nonGiftAid: string }
  cgt: CgtPack | null
  computation: ComputationPack | null
  computationError: string | null
  attention: string[]
}

export interface TaxPackInput {
  profileName: string
  summary: TaxYearSummary
  sources: IncomeSource[]
  records: IncomeRecord[]
  catalogue: LineTypeInfo[]
  cgt: CapitalGainsResponse | null
  liability: TaxLiability | null
  liabilityError?: string | null
  generatedAt: Date
  currency: string
}

/** The one place that reads an RSU vest's link state, so a change to how vests link touches only this. */
export function rsuLinkStatusOf(vest: RsuVestSummary): RsuLinkStatus {
  return vest.status
}

function plural(n: number, one: string, many: string): string {
  return n === 1 ? one : many
}

function readinessLines(summary: TaxYearSummary, currency: string): ReadinessLine[] {
  const lines: ReadinessLine[] = []
  for (const e of summary.employment) {
    const missing = missingMonths(summary.tax_year, e.months_covered).length
    const checkText = e.check ? `P60 ${e.check.status}` : "no P60 recorded"
    lines.push({
      label: e.name,
      detail: `${12 - missing} of 12 months, ${checkText}`,
      ok: !!e.check && e.check.status !== "gap",
    })
  }
  for (const b of summary.self_employment) {
    const unmapped = b.bank_expenses.unmapped.length
    const checkGap = b.check?.status === "gap"
    const months = b.months_covered.length
    const mapped = unmapped === 0
      ? "all expense categories mapped"
      : `${unmapped} unmapped expense ${plural(unmapped, "category", "categories")}`
    lines.push({
      label: b.name,
      detail: `${months} ${plural(months, "month", "months")} of sales, ${mapped}${checkGap ? ", accounts check has a gap" : ""}`,
      ok: months > 0 && unmapped === 0 && !checkGap,
    })
  }
  const interest = summary.interest
  const accounts = interest.by_account.length
  lines.push({
    label: "Interest",
    detail: accounts === 0
      ? "No interest totals for this tax year"
      : `${accounts} ${plural(accounts, "account", "accounts")}: ${fmt(interest.taxable_total, currency)} taxable, ${fmt(interest.non_taxable_total, currency)} tax-free`,
    ok: accounts > 0,
  })
  const donations = summary.donations
  lines.push({
    label: "Gift Aid",
    detail: Number(donations.gift_aid_total) === 0
      ? "Nil for this tax year"
      : `${fmt(donations.gift_aid_total, currency)} Gift Aid, ${fmt(donations.non_gift_aid_total, currency)} not Gift Aid`,
    ok: true,
  })
  return lines
}

function employerPack(
  source: IncomeSource,
  summary: EmploymentSourceSummary | undefined,
  yearRecords: IncomeRecord[],
  catalogue: LineTypeInfo[],
  fallbackCurrency: string,
): EmployerPack {
  const records = sortRecords(yearRecords.filter((r) => r.source_id === source.id))
  const { box, shown } = visibleColumns(catalogue, "employment", records)
  const columns = [...box, ...shown].map((c) => ({ lineType: c.line_type, label: c.label }))
  const lineTypes = columns.map((c) => c.lineType)
  const totalsByType = columnTotals(records, lineTypes)
  const payslips = records.filter((r) => r.kind === "period")
  const boxes = summary?.boxes
  const loan = boxes ? sumMoney([boxes.student_loan, boxes.postgraduate_loan]) : "0.00"
  const check = summary?.check
  return {
    sourceId: source.id,
    name: source.name,
    payeReference: source.identifiers.paye_reference ?? null,
    currency: records[0]?.currency ?? fallbackCurrency,
    boxPay: boxes?.pay ?? "0.00",
    boxTax: boxes?.tax ?? "0.00",
    studentLoan: Number(loan) > 0 ? loan : null,
    p60: check
      ? {
          status: check.status,
          pay: check.pay,
          tax: check.tax,
          payDifference: check.pay_difference,
          taxDifference: check.tax_difference,
        }
      : null,
    columns,
    rows: records.map((r) => ({
      label: r.kind === "year_end_adjustment" ? "Year-end adjustment" : (r.pay_date ?? r.period_end),
      cells: lineTypes.map((lt) => recordCell(r, lt)),
    })),
    totals: lineTypes.map((lt) => totalsByType[lt] ?? null),
    bankLinked: {
      linked: payslips.filter((r) => r.transaction_ids.length > 0).length,
      total: payslips.length,
    },
    rsu: (summary?.rsu ?? []).map((v) => {
      const record = records.find((r) => r.id === v.record_id)
      return {
        month: record ? recordMonth(record) : "",
        vestValue: v.vest_value,
        eventValue: v.event_value ?? null,
        status: rsuLinkStatusOf(v),
      }
    }),
  }
}

function selfEmploymentPack(s: SelfEmploymentSummary): SelfEmploymentPack {
  return {
    name: s.name,
    monthsWithSales: s.months_covered.length,
    turnover: s.turnover,
    totalExpenses: s.total_expenses,
    netProfit: s.net_profit,
  }
}

const RSU_STATUS_TEXT: Record<RsuLinkStatus, string> = {
  unlinked: "not linked to a vest event",
  matched: "matched",
  mismatch: "linked vest event value does not match",
}

/** Everything the pack flags as missing or needing a look; empty when nothing is outstanding. */
export function attentionItems(summary: TaxYearSummary, employers: EmployerPack[], currency: string): string[] {
  const items: string[] = []
  for (const e of summary.employment) {
    const pack = employers.find((p) => p.sourceId === e.source_id)
    if (!pack || pack.rows.length === 0) {
      items.push(`${e.name}: no payslips recorded`)
    } else {
      const missing = missingMonths(summary.tax_year, e.months_covered)
      if (missing.length > 0) items.push(`${e.name}: no payslip for ${missing.join(", ")}`)
    }
    if (!e.check) {
      items.push(`${e.name}: no P60 recorded`)
    } else if (e.check.status === "gap") {
      items.push(
        `${e.name}: P60 does not match the payslips (pay ${fmt(e.check.pay_difference, currency)}, tax ${fmt(e.check.tax_difference, currency)})`,
      )
    }
    if (!pack) continue
    for (const v of pack.rsu) {
      if (v.status !== "matched") items.push(`${e.name}: RSU vest ${v.month || "(undated)"} ${RSU_STATUS_TEXT[v.status]}`)
    }
    const unlinked = pack.bankLinked.total - pack.bankLinked.linked
    if (unlinked > 0) {
      items.push(`${e.name}: ${unlinked} of ${pack.bankLinked.total} payslips not linked to a bank credit`)
    }
  }
  return [...items, ...summary.warnings]
}

const COMPUTATION_UNAVAILABLE = "The tax computation is unavailable: it could not be fetched when this pack was generated."

function cgtLine(l: TaxLiability): string {
  const { cgt, currency } = l
  if (cgt.status === "unavailable") return `Not included: ${cgt.reason ?? "figures unavailable"}`
  if (cgt.status === "none") return "No chargeable gains"
  return `Capital gains tax ${fmt(cgt.tax, currency)}`
}

function paymentsOnAccountLine(l: TaxLiability): string {
  const poa = l.payments_on_account
  if (!poa.required) return `Payments on account: ${poa.reason}`
  return `Payments on account for next year, not in the balance: two of ${fmt(poa.each, l.currency)} on ${poa.due_dates.join(" and ")}`
}

/** The liability as printable lines, every amount already formatted. Pure; does no tax arithmetic. */
export function computationPack(l: TaxLiability): ComputationPack {
  const c = l.currency
  const loan = l.student_loan
  const hasLoan = isPositiveMoney(loan.deducted_by_employer) || isPositiveMoney(loan.postgraduate_deducted_by_employer)
  return {
    items: [...l.items]
      .sort((a, b) => treatmentRank(a.treatment) - treatmentRank(b.treatment))
      .map((i) => ({
        label: i.label,
        treatment: TREATMENT_LABEL[i.treatment],
        amount: fmt(i.amount, c),
        excluded: i.treatment === "excluded",
        note: i.note ?? null,
      })),
    steps: l.steps.map((s) => ({
      label: stepLabel(s),
      amount: s.amount === undefined ? null : fmt(s.amount, c),
      kind: s.kind,
      detail: s.detail ?? null,
    })),
    slices: l.slices.map((s) => ({
      income: INCOME_TYPE_LABEL[s.income_type],
      band: BAND_LABEL[s.band],
      amount: fmt(s.amount, c),
      rate: ratePercent(s.rate),
      tax: fmt(s.tax, c),
    })),
    cgtLine: cgtLine(l),
    taxPaid: l.tax_paid.map((p) => ({ label: p.label, amount: fmt(paidLineAmount(p.amount), c) })),
    totalPaid: fmt(l.total_paid, c),
    balance: {
      label: balanceLabel(l.outcome),
      amount: fmt(l.outcome === "refund" ? absMoney(l.balance) : l.balance, c),
      dueBy: l.outcome === "due" ? (l.balance_due_by ?? null) : null,
    },
    paymentsOnAccountLine: paymentsOnAccountLine(l),
    studentLoanLine: hasLoan
      ? `Student loan deducted by employer ${fmt(loan.deducted_by_employer, c)}, postgraduate ${fmt(loan.postgraduate_deducted_by_employer, c)}. ${loan.note}`
      : null,
    warnings: l.warnings,
    notes: [ROUNDING_NOTE, SCOPE_NOTE],
  }
}

export function buildTaxPack(input: TaxPackInput): TaxPack {
  const { summary, sources, records, catalogue, currency } = input
  const yearRecords = records.filter((r) => r.tax_year === summary.tax_year)
  const employers = sources
    .filter((s) => s.source_type === "employment")
    .map((s) => employerPack(s, summary.employment.find((e) => e.source_id === s.id), yearRecords, catalogue, currency))
  return {
    profileName: input.profileName,
    taxYear: summary.tax_year,
    startDate: summary.start_date,
    endDate: summary.end_date,
    generatedAt: input.generatedAt.toISOString().slice(0, 10),
    currency,
    readiness: readinessLines(summary, currency),
    employers,
    selfEmployment: summary.self_employment.map(selfEmploymentPack),
    interest: {
      accounts: summary.interest.by_account,
      taxableTotal: summary.interest.taxable_total,
      nonTaxableTotal: summary.interest.non_taxable_total,
    },
    donations: { giftAid: summary.donations.gift_aid_total, nonGiftAid: summary.donations.non_gift_aid_total },
    cgt: input.cgt ? { summary: input.cgt.summary, disposalCount: input.cgt.realized_events.length } : null,
    computation: input.liability ? computationPack(input.liability) : null,
    computationError: input.liability ? null : input.liabilityError ? `The tax computation is unavailable: ${input.liabilityError}` : COMPUTATION_UNAVAILABLE,
    attention: [...new Set([...attentionItems(summary, employers, currency), ...(input.liability?.warnings ?? [])])],
  }
}
