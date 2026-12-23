import { pdf } from "@react-pdf/renderer"
import { describe, expect, it } from "vitest"
import { TaxPackDocument } from "./tax_pack_document"
import type { ComputationPack, EmployerPack, TaxPack } from "./tax_pack_data"

function employer(rows: number): EmployerPack {
  return {
    sourceId: "s1", name: "Acme Ltd", payeReference: "123/AB45", currency: "GBP",
    boxPay: "2000.00", boxTax: "200.00", studentLoan: "50.00",
    p60: { status: "gap", pay: "2100.00", tax: "200.00", payDifference: "100.00", taxDifference: "0.00" },
    columns: [{ lineType: "taxable_pay", label: "Taxable pay" }, { lineType: "paye_tax", label: "PAYE" }],
    rows: Array.from({ length: rows }, (_, i) => ({ label: `2025-05-${String((i % 28) + 1).padStart(2, "0")}`, cells: ["1000.00", null] })),
    totals: ["2000.00", null],
    bankLinked: { linked: 1, total: rows },
    rsu: [{ month: "2025-06", vestValue: "500.00", eventValue: null, status: "unlinked" }],
  }
}

const COMPUTATION: ComputationPack = {
  items: [
    { label: "Acme Ltd: taxable pay", treatment: "Earnings and other", amount: "£40,000.00", excluded: false, note: null },
    { label: "Tax-free interest", treatment: "Excluded", amount: "£300.00", excluded: true, note: "Not taxable" },
  ],
  steps: [
    { label: "Total income", amount: "£40,000.00", kind: "subtotal", detail: null },
    { label: "Balance due", amount: "£126.00", kind: "total", detail: null },
  ],
  slices: [{ income: "Earnings and other", band: "Basic rate", amount: "£27,430.00", rate: "20%", tax: "£5,486.00" }],
  cgtLine: "No chargeable gains",
  taxPaid: [{ label: "Tax deducted through PAYE", amount: "£5,400.00" }],
  totalPaid: "£5,400.00",
  balance: { label: "Balance due", amount: "£126.00", dueBy: "2027-01-31" },
  paymentsOnAccountLine: "Payments on account: below the threshold",
  studentLoanLine: null,
  warnings: ["Made-up warning"],
  notes: ["A footnote"],
}

const PACK: TaxPack = {
  profileName: "Sam", taxYear: "2025-26", startDate: "2025-04-06", endDate: "2026-04-05",
  generatedAt: "2026-05-01", currency: "GBP",
  readiness: [{ label: "Acme Ltd", detail: "2 of 12 months, P60 gap", ok: false }],
  employers: [employer(60)],
  selfEmployment: [{ name: "Shop", monthsWithSales: 3, turnover: "900.00", totalExpenses: "400.00", netProfit: "500.00" }],
  interest: {
    accounts: [{ account_id: "a1", account_name: "Saver", taxable: "10.00", non_taxable: "0.00", joint_share_of: 2 }],
    taxableTotal: "10.00", nonTaxableTotal: "0.00",
  },
  donations: { giftAid: "20.00", nonGiftAid: "0.00" },
  cgt: null,
  computation: COMPUTATION,
  computationError: null,
  attention: ["Acme Ltd: no P60 recorded"],
}

describe("TaxPackDocument", () => {
  it("renders a long pack to a non-empty PDF", async () => {
    const blob = await pdf(<TaxPackDocument pack={PACK} />).toBlob()
    expect(blob.size).toBeGreaterThan(1000)
  }, 30000)

  it("puts the computation on page 1 ahead of the schedules", () => {
    const pages = TaxPackDocument({ pack: PACK }).props.children as { props: { children: unknown } }[]
    const first = JSON.stringify(pages[0].props.children)
    expect(first).toContain("Tax computation")
    expect(first).toContain("£126.00")
    expect(first).toContain("Excluded")
    expect(JSON.stringify(pages[1].props.children)).toContain("Tax return pack")
  })

  it("prints the earlier years line on the computation page and says nothing is outstanding when there are no warnings", () => {
    const label = "Less: PAYE collected for earlier years through the tax code"
    const computation: ComputationPack = {
      ...COMPUTATION,
      taxPaid: [...COMPUTATION.taxPaid, { label, amount: "£1,000.00" }],
      warnings: [],
    }
    const pack: TaxPack = { ...PACK, computation, attention: [] }
    const pages = TaxPackDocument({ pack }).props.children as { props: { children: unknown } }[]
    expect(JSON.stringify(pages[0].props.children)).toContain(label)
    expect(JSON.stringify(pages[1].props.children)).toContain("Nothing outstanding.")
  })

  it("prints a clear line when the computation is unavailable", async () => {
    const pack: TaxPack = { ...PACK, computation: null, computationError: "The tax computation is unavailable" }
    const pages = TaxPackDocument({ pack }).props.children as { props: { children: unknown } }[]
    expect(JSON.stringify(pages[0].props.children)).toContain("The tax computation is unavailable")
    const blob = await pdf(<TaxPackDocument pack={pack} />).toBlob()
    expect(blob.size).toBeGreaterThan(1000)
  }, 30000)

  it("renders an empty pack", async () => {
    const empty: TaxPack = { ...PACK, employers: [], selfEmployment: [], attention: [], interest: { accounts: [], taxableTotal: "0.00", nonTaxableTotal: "0.00" } }
    const blob = await pdf(<TaxPackDocument pack={empty} />).toBlob()
    expect(blob.size).toBeGreaterThan(1000)
  }, 30000)
})
