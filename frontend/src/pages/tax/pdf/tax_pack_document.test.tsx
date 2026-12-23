import { pdf } from "@react-pdf/renderer"
import { describe, expect, it } from "vitest"
import { TaxPackDocument } from "./tax_pack_document"
import type { EmployerPack, TaxPack } from "./tax_pack_data"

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
  attention: ["Acme Ltd: no P60 recorded"],
}

describe("TaxPackDocument", () => {
  it("renders a long pack to a non-empty PDF", async () => {
    const blob = await pdf(<TaxPackDocument pack={PACK} />).toBlob()
    expect(blob.size).toBeGreaterThan(1000)
  }, 30000)

  it("renders an empty pack", async () => {
    const empty: TaxPack = { ...PACK, employers: [], selfEmployment: [], attention: [], interest: { accounts: [], taxableTotal: "0.00", nonTaxableTotal: "0.00" } }
    const blob = await pdf(<TaxPackDocument pack={empty} />).toBlob()
    expect(blob.size).toBeGreaterThan(1000)
  }, 30000)
})
