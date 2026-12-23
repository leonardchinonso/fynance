import { describe, expect, it } from "vitest"
import type { TaxLiability } from "@/bindings/TaxLiability"
import { mockTaxLiability } from "@/data/mock_tax_liability"
import { fmt } from "./pdf_format"
import { buildTaxSummary } from "./tax_summary_data"
import { fullLiability } from "./tax_summary_fixtures"

const plain = (): TaxLiability => mockTaxLiability("2025-26", "p1")
const build = (l: TaxLiability) => buildTaxSummary(l, "Sam")

describe("buildTaxSummary, plain employment", () => {
  const s = build(plain())

  it("heads the page with the year, the profile and the dates", () => {
    expect(s.title).toBe("Tax calculation summary 2025-26")
    expect(s.profileName).toBe("Sam")
    expect(s.period).toBe("2025-04-06 to 2026-04-05")
  })

  it("lists income by type, with foreign interest left blank rather than 0.00", () => {
    expect(s.income).toEqual([
      { label: "Pay from employment", amount: "£40,000.00" },
      { label: "UK interest", amount: "£1,200.00" },
      { label: "Foreign interest", amount: null },
      { label: "Dividends", amount: "£0.00" },
    ])
    expect(s.totalIncome).toBe("£41,200.00")
  })

  it("lists one row per slice with a positive amount", () => {
    expect(s.bands).toEqual([
      { label: "Earnings and other, Basic rate", amount: "£27,430.00", rate: "20%", tax: "£5,486.00" },
      { label: "Savings, Personal savings allowance", amount: "£1,000.00", rate: "0%", tax: "£0.00" },
      { label: "Savings, Basic rate", amount: "£200.00", rate: "20%", tax: "£40.00" },
    ])
    const withNil: TaxLiability = {
      ...plain(),
      slices: [...plain().slices, { income_type: "dividends", band: "basic", amount: "0.00", rate: "0.0875", tax: "0.00" }],
    }
    expect(build(withNil).bands).toHaveLength(3)
  })

  it("shows tax charged, deducted and underpaid, and no Class 4 or capital gains figures", () => {
    expect(s.incomeTaxCharged).toBe("£5,526.00")
    expect(s.taxDeducted).toBe("£5,400.00")
    expect(s.incomeTaxSettlement).toEqual({ label: "Income tax underpaid", amount: "£126.00" })
    expect(s.class4).toBeNull()
    expect(s.capitalGains).toEqual({ kind: "none", text: "No chargeable gains" })
    expect(s.paymentsOnAccount).toBeNull()
  })

  it("ends on the liability's balance, with its due date", () => {
    const l = plain()
    expect(s.final).toEqual({ label: "Income and Capital Gains Tax due", amount: fmt(l.balance, "GBP"), dueBy: "2027-01-31" })
  })

  it("has one line of small print with no warnings pointer", () => {
    expect(s.footnote).toContain("England, Wales and Northern Ireland rates")
    expect(s.footnote).toContain("Interest is shown as UK interest")
    expect(s.footnote).not.toContain("warnings")
  })
})

describe("buildTaxSummary, settlement wording", () => {
  const withPaye = (amount: string, balance: string, outcome: TaxLiability["outcome"]): TaxLiability => ({
    ...plain(),
    tax_paid: [{ key: "paye", label: "PAYE", amount }],
    total_paid: amount,
    balance,
    outcome,
  })

  it("shows an overpayment as a positive figure under its own label, and a refund as the final line", () => {
    const s = build(withPaye("5601.50", "-75.50", "refund"))
    expect(s.incomeTaxSettlement).toEqual({ label: "Income tax overpaid", amount: "£75.50" })
    expect(s.final).toEqual({ label: "Income and Capital Gains Tax overpaid, refund due", amount: "£75.50", dueBy: null })
  })

  it("says paid in full, with no amount, when tax deducted equals tax charged", () => {
    const s = build(withPaye("5526.00", "0.00", "nil"))
    expect(s.incomeTaxSettlement).toEqual({ label: "Income tax paid in full", amount: null })
    expect(s.final).toEqual({ label: "Nothing to pay", amount: "£0.00", dueBy: null })
  })
})

describe("buildTaxSummary, everything present", () => {
  const l = fullLiability()
  const s = build(l)

  it("adds self-employment and dividends to the income rows", () => {
    expect(s.income.map((r) => r.label)).toEqual([
      "Pay from employment", "Profit from self-employment", "UK interest", "Foreign interest", "Dividends",
    ])
    expect(s.income[1].amount).toBe("£3,000.00")
    expect(s.income[4].amount).toBe("£700.00")
    expect(s.totalIncome).toBe("£44,900.00")
  })

  it("nets the earlier years line into tax deducted and leaves payments on account out of it", () => {
    expect(s.taxDeducted).toBe("£8,850.00")
    expect(s.incomeTaxSettlement).toEqual({ label: "Income tax underpaid", amount: "£1,666.85" })
    expect(s.paymentsOnAccount).toBe("£300.00")
  })

  it("shows Class 4 and the engine's capital gains figures", () => {
    expect(s.class4).toBe("£180.00")
    expect(s.capitalGains).toEqual({ kind: "computed", taxableGain: "£6,000.00", tax: "£1,200.00" })
  })

  it("ends on the liability's balance, with the Class 4 wording and a pointer to the warnings", () => {
    expect(s.final.label).toBe("Income Tax, Class 4 National Insurance and Capital Gains Tax due")
    expect(s.final.amount).toBe(fmt(l.balance, "GBP"))
    expect(s.footnote).toContain("See the full calculation for warnings.")
  })
})

describe("buildTaxSummary, capital gains", () => {
  it("says so when capital gains tax could not be calculated", () => {
    const l: TaxLiability = {
      ...plain(),
      cgt: { status: "unavailable", derived_headroom: "0.00", stored_headroom: "0.00", tax: "0.00", reason: "A rate is missing" },
    }
    expect(build(l).capitalGains).toEqual({ kind: "unavailable", text: "Capital gains tax could not be calculated" })
  })
})
