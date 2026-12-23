import { describe, expect, it } from "vitest"
import { balanceLabel, ratePercent, treatmentRank } from "./liability_format"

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
