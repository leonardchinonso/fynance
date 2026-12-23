import { describe, expect, it } from "vitest"
import type { IncomeLineType } from "@/bindings/IncomeLineType"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { IncomeSource } from "@/bindings/IncomeSource"
import type { LineTypeInfo } from "@/bindings/LineTypeInfo"
import type { RsuVestSummary } from "@/bindings/RsuVestSummary"
import type { TaxYearSummary } from "@/bindings/TaxYearSummary"
import type { TaxLiability } from "@/bindings/TaxLiability"
import { mockTaxLiability } from "@/data/mock_tax_liability"
import { buildTaxPack, rsuLinkStatusOf } from "./tax_pack_data"

function info(line_type: IncomeLineType, summed: boolean): LineTypeInfo {
  return { line_type, source_type: "employment", label: line_type, summed, sign: 1, form: "", box_ref: "", note: "" }
}

const CATALOGUE = [info("taxable_pay", true), info("gross_pay", true), info("paye_tax", true), info("net_pay", false)]

const SOURCE: IncomeSource = {
  id: "s1", profile_id: "p1", source_type: "employment", name: "Acme Ltd",
  identifiers: { paye_reference: "123/AB45" }, account_ids: [], expense_category_map: {},
  active: true, created_at: "", updated_at: "",
}

function payslip(id: string, payDate: string, linked: boolean): IncomeRecord {
  return {
    id, source_id: "s1", kind: "period", period_start: payDate.slice(0, 8) + "01", period_end: payDate,
    pay_date: payDate, tax_year: "2025-26", currency: "GBP",
    transaction_ids: linked ? ["t1"] : [], document_ids: [], origin: "manual",
    line_items: [
      ["taxable_pay", "1000.00"], ["paye_tax", "100.00"], ["net_pay", "900.00"],
    ].map(([line_type, amount], i) => ({
      id: `${id}_${i}`, line_type: line_type as IncomeLineType, amount, currency: "GBP", basis: "period" as const, investment_event_ids: [],
    })),
    created_at: "", updated_at: "",
  }
}

function summary(over: Partial<TaxYearSummary["employment"][number]> = {}, warnings: string[] = []): TaxYearSummary {
  return {
    tax_year: "2025-26", start_date: "2025-04-06", end_date: "2026-04-05", profile_id: "p1",
    employment: [{
      source_id: "s1", name: "Acme Ltd", paye_reference: "123/AB45", record_count: 2,
      months_covered: ["2025-04", "2025-05"],
      boxes: { pay: "2000.00", tax: "200.00", student_loan: "0.00", postgraduate_loan: "0.00" },
      shown: { gross_pay: "0.00", employee_ni: "0.00", employee_pension: "0.00", rsu_vest_value: "0.00", rsu_tax: "0.00", net_pay: "1800.00" },
      check: { check_id: "c1", pay: "2000.00", tax: "200.00", pay_difference: "0.00", tax_difference: "0.00", status: "matched" },
      rsu: [],
      ...over,
    }],
    self_employment: [],
    interest: { taxable_total: "10.00", non_taxable_total: "5.00", by_account: [] },
    donations: { gift_aid_total: "0.00", non_gift_aid_total: "0.00" },
    cgt_link: { start_date: "2025-04-06", end_date: "2026-04-05" },
    warnings,
  }
}

function build(s: TaxYearSummary, records: IncomeRecord[], liability: TaxLiability | null = null) {
  return buildTaxPack({
    profileName: "Sam", summary: s, sources: [SOURCE], records, catalogue: CATALOGUE,
    cgt: null, liability, generatedAt: new Date("2026-05-01T10:00:00Z"), currency: "GBP",
  })
}

describe("buildTaxPack", () => {
  it("builds the employer table with totals and bank-link counts", () => {
    const pack = build(summary(), [payslip("r1", "2025-04-30", true), payslip("r2", "2025-05-30", false)])
    const e = pack.employers[0]
    expect(e.columns.map((c) => c.lineType)).toEqual(["taxable_pay", "paye_tax", "net_pay"])
    expect(e.rows.map((r) => r.label)).toEqual(["2025-04-30", "2025-05-30"])
    expect(e.totals).toEqual(["2000.00", "200.00", "1800.00"])
    expect(e.bankLinked).toEqual({ linked: 1, total: 2 })
    expect(e.payeReference).toBe("123/AB45")
    expect(e.studentLoan).toBeNull()
    expect(pack.generatedAt).toBe("2026-05-01")
  })

  it("ignores records from other tax years", () => {
    const other = { ...payslip("r3", "2024-05-30", true), tax_year: "2024-25" }
    expect(build(summary(), [payslip("r1", "2025-04-30", true), other]).employers[0].rows).toHaveLength(1)
  })

  it("lists months with no payslip, unlinked payslips and warnings", () => {
    const pack = build(summary({}, ["Check the interest figure"]), [payslip("r1", "2025-04-30", false)])
    expect(pack.attention).toContain("Acme Ltd: no payslip for 2025-06, 2025-07, 2025-08, 2025-09, 2025-10, 2025-11, 2025-12, 2026-01, 2026-02, 2026-03")
    expect(pack.attention).toContain("Acme Ltd: 1 of 1 payslips not linked to a bank credit")
    expect(pack.attention.at(-1)).toBe("Check the interest figure")
  })

  it("flags a missing P60, a P60 gap and unlinked or mismatched vests", () => {
    const vests: RsuVestSummary[] = [
      { record_id: "r1", line_item_id: "x", vest_value: "500.00", investment_event_ids: [], status: "unlinked" },
      { record_id: "r1", line_item_id: "y", vest_value: "300.00", investment_event_ids: ["e1"], event_value: "250.00", status: "mismatch" },
    ]
    const gap = build(
      summary({
        rsu: vests,
        check: { check_id: "c1", pay: "2100.00", tax: "200.00", pay_difference: "100.00", tax_difference: "0.00", status: "gap" },
      }),
      [payslip("r1", "2025-04-30", true)],
    )
    expect(gap.attention.some((a) => a.includes("P60 does not match"))).toBe(true)
    expect(gap.attention.filter((a) => a.includes("RSU vest 2025-04"))).toHaveLength(2)

    const none = build(summary({ check: undefined }), [payslip("r1", "2025-04-30", true)])
    expect(none.attention).toContain("Acme Ltd: no P60 recorded")
  })

  it("reports an employer with no records without a month list", () => {
    const pack = build(summary({ months_covered: [], check: undefined }), [])
    expect(pack.attention).toContain("Acme Ltd: no payslips recorded")
    expect(pack.attention.some((a) => a.includes("no payslip for"))).toBe(false)
  })

  it("has nothing outstanding when everything is in place", () => {
    const months = ["2025-04", "2025-05", "2025-06", "2025-07", "2025-08", "2025-09", "2025-10", "2025-11", "2025-12", "2026-01", "2026-02", "2026-03"]
    const pack = build(summary({ months_covered: months }), [payslip("r1", "2025-04-30", true)])
    expect(pack.attention).toEqual([])
  })
})

describe("buildTaxPack computation", () => {
  const records = [payslip("r1", "2025-04-30", true)]

  it("maps the liability into printable lines with excluded items marked", () => {
    const c = build(summary(), records, mockTaxLiability("2025-26", "p1")).computation
    expect(c).not.toBeNull()
    expect(c!.balance).toEqual({ label: "Balance due", amount: "£126.00", dueBy: "2027-01-31" })
    expect(c!.items.map((i) => i.excluded)).toEqual([false, false, true, false])
    expect(c!.slices[0]).toMatchObject({ band: "Basic rate", rate: "20%", tax: "£5,486.00" })
    expect(c!.steps.at(-1)).toMatchObject({ label: "Balance to pay", amount: "£126.00" })
    expect(c!.steps.find((s) => s.label.includes("PAYE"))?.label).toBe("Less: Tax deducted through PAYE")
    expect(c!.studentLoanLine).toContain("£900.00")
  })

  it("prints the earlier years line once, as a positive Less row, and carries it into the balance", () => {
    const c = build(summary(), records, mockTaxLiability("2025-26", "p1", "1000.00")).computation!
    const label = "Less: PAYE collected for earlier years through the tax code"
    expect(c.taxPaid).toEqual([
      { label: "Tax deducted through PAYE", amount: "£5,400.00" },
      { label, amount: "£1,000.00" },
    ])
    expect(c.steps.filter((s) => s.label.includes("earlier years"))).toEqual([
      expect.objectContaining({ label, amount: "£1,000.00", kind: "deduction" }),
    ])
    expect(c.totalPaid).toBe("£4,400.00")
    expect(c.balance.amount).toBe("£1,126.00")
  })

  it("keeps the scope footnote as the one place the caveat lives", () => {
    const c = build(summary(), records, mockTaxLiability("2025-26", "p1")).computation!
    expect(c.warnings).toEqual(["Capital gains tax is not included because no disposals were found."])
    expect(c.notes.join(" ")).toContain("England, Wales and Northern Ireland rates only")
  })

  it("shows a refund as a positive amount", () => {
    const refund: TaxLiability = { ...mockTaxLiability("2025-26", "p1"), balance: "-75.50", outcome: "refund" }
    const c = build(summary(), records, refund).computation!
    expect(c.balance).toEqual({ label: "Refund", amount: "£75.50", dueBy: null })
  })

  it("appends liability warnings to attention without duplicates", () => {
    const l = mockTaxLiability("2025-26", "p1")
    const pack = build(summary({}, [l.warnings[0]]), records, l)
    expect(pack.attention.filter((a) => a === l.warnings[0])).toHaveLength(1)
  })

  it("records why the computation is missing when the liability is null", () => {
    const pack = build(summary(), records, null)
    expect(pack.computation).toBeNull()
    expect(pack.computationError).toContain("unavailable")
  })
})

describe("rsuLinkStatusOf", () => {
  it("reads the summary status", () => {
    expect(rsuLinkStatusOf({ record_id: "r", line_item_id: "l", vest_value: "1.00", investment_event_ids: [], status: "matched" })).toBe("matched")
  })
})
