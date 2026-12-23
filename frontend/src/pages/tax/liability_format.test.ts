import { describe, expect, it } from "vitest"
import { balanceLabel, paidLineAmount, ratePercent, stepLabel, treatmentRank } from "./liability_format"

describe("ratePercent", () => {
  it.each([
    ["0.20", "20%"],
    ["0.2", "20%"],
    ["0.0875", "8.75%"],
    ["0.00", "0%"],
    ["0", "0%"],
    ["1", "100%"],
  ])("formats %s as %s", (rate, expected) => {
    expect(ratePercent(rate)).toBe(expected)
  })
})

describe("balanceLabel", () => {
  it("names each outcome", () => {
    expect(balanceLabel("due")).toBe("Balance due")
    expect(balanceLabel("refund")).toBe("Refund")
    expect(balanceLabel("nil")).toBe("Nothing to pay")
  })
})

describe("treatmentRank", () => {
  it("puts taxable rows before excluded and information rows", () => {
    expect(treatmentRank("savings")).toBeLessThan(treatmentRank("excluded"))
    expect(treatmentRank("excluded")).toBeLessThan(treatmentRank("info"))
  })
})

describe("paidLineAmount", () => {
  it("prints a negative paid line as its magnitude and leaves the others alone", () => {
    expect(paidLineAmount("-100.00")).toBe("100.00")
    expect(paidLineAmount("300.00")).toBe("300.00")
  })
})

describe("stepLabel", () => {
  it("prefixes deductions once", () => {
    expect(stepLabel({ kind: "deduction", label: "Gift Aid grossed up" })).toBe("Less: Gift Aid grossed up")
    expect(stepLabel({ kind: "deduction", label: "Less tax paid" })).toBe("Less tax paid")
    expect(stepLabel({ kind: "deduction", label: "Less: PAYE collected for earlier years through the tax code" })).toBe(
      "Less: PAYE collected for earlier years through the tax code",
    )
    expect(stepLabel({ kind: "income", label: "Pay" })).toBe("Pay")
  })
})
