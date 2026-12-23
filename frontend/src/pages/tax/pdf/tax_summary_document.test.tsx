import { pdf } from "@react-pdf/renderer"
import { describe, expect, it } from "vitest"
import type { TaxLiability } from "@/bindings/TaxLiability"
import { mockTaxLiability } from "@/data/mock_tax_liability"
import { TaxSummaryDocument } from "./tax_summary_document"
import { buildTaxSummary } from "./tax_summary_data"
import { fullLiability } from "./tax_summary_fixtures"

async function pageCount(liability: TaxLiability): Promise<{ pages: number; size: number }> {
  const blob = await pdf(<TaxSummaryDocument summary={buildTaxSummary(liability, "Sam")} />).toBlob()
  const bytes = new TextDecoder("latin1").decode(await blob.arrayBuffer())
  return { pages: (bytes.match(/\/Type\s*\/Page(?!s)/g) ?? []).length, size: blob.size }
}

describe("TaxSummaryDocument", () => {
  it("fits the worst case on exactly one A4 page", async () => {
    const { pages, size } = await pageCount(fullLiability())
    expect(size).toBeGreaterThan(1000)
    expect(pages).toBe(1)
  }, 30000)

  it("fits a plain employment case on one page", async () => {
    const { pages } = await pageCount(mockTaxLiability("2025-26", "p1"))
    expect(pages).toBe(1)
  }, 30000)

  it("counts a second page when the liability is far too long, so the one-page check can fail", async () => {
    const l = fullLiability()
    const long: TaxLiability = { ...l, slices: Array.from({ length: 80 }, () => l.slices[0]) }
    expect((await pageCount(long)).pages).toBeGreaterThan(1)
  }, 30000)
})
