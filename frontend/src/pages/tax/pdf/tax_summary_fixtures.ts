import type { LiabilityItem } from "@/bindings/LiabilityItem"
import type { TaxComputation } from "@/bindings/TaxComputation"
import type { TaxLiability } from "@/bindings/TaxLiability"
import type { TaxSlice } from "@/bindings/TaxSlice"
import { mockTaxLiability } from "@/data/mock_tax_liability"

export function cgtComputation(taxableGain: string, tax: string): TaxComputation {
  return {
    tax_year: "2025-26",
    bands: [],
    total_gains: "9000.00",
    current_year_losses_applied: "0.00",
    brought_forward_losses_applied: "0.00",
    brought_forward_losses_remaining: "0.00",
    aea_applied: "3000.00",
    taxable_gain: taxableGain,
    tax_due: tax,
    inputs: {
      profile_id: "p1",
      tax_year: "2025-26",
      brought_forward_losses: "0",
      allowable_income_remaining: "0",
      aea_claimed: true,
      tax_deducted_at_source: "0",
      payments_on_account_paid: "0",
      earlier_years_underpaid_in_code: "0",
      updated_at: null,
    },
  }
}

function item(key: string, source: LiabilityItem["source"], treatment: LiabilityItem["treatment"], amount: string): LiabilityItem {
  return { key, label: key, source, amount, treatment }
}

function slice(income_type: TaxSlice["income_type"], band: TaxSlice["band"], amount: string, rate: string, tax: string): TaxSlice {
  return { income_type, band, amount, rate, tax }
}

/**
 * Every section of the summary at once: all three income types with every band,
 * self-employment, Class 4, computed CGT, payments on account, tax deducted at
 * source and an earlier-years line. Made-up round figures.
 */
export function fullLiability(): TaxLiability {
  return {
    ...mockTaxLiability("2025-26", "p1"),
    items: [
      item("pay", "employment", "non_savings", "40000.00"),
      item("profit", "self_employment", "non_savings", "3000.00"),
      item("interest", "interest", "savings", "1200.00"),
      item("dividends", "dividends", "dividends", "700.00"),
    ],
    totals: { non_savings: "43000.00", savings: "1200.00", dividends: "700.00", total_income: "44900.00" },
    slices: [
      slice("non_savings", "basic", "20000.00", "0.20", "4000.00"),
      slice("non_savings", "higher", "10000.00", "0.40", "4000.00"),
      slice("non_savings", "additional", "5000.00", "0.45", "2250.00"),
      slice("savings", "starting", "5000.00", "0.00", "0.00"),
      slice("savings", "personal_savings", "500.00", "0.00", "0.00"),
      slice("savings", "basic", "300.00", "0.20", "60.00"),
      slice("savings", "higher", "200.00", "0.40", "80.00"),
      slice("savings", "additional", "100.00", "0.45", "45.00"),
      slice("dividends", "dividend_allowance", "500.00", "0.00", "0.00"),
      slice("dividends", "basic", "100.00", "0.0875", "8.75"),
      slice("dividends", "higher", "100.00", "0.3375", "33.75"),
      slice("dividends", "additional", "100.00", "0.3935", "39.35"),
    ],
    income_tax: "10516.85",
    class4: { profits: "3000.00", main_amount: "3000.00", main_rate: "0.06", additional_amount: "0.00", additional_rate: "0.02", total: "180.00" },
    cgt: {
      status: "computed",
      derived_headroom: "0.00",
      stored_headroom: "0.00",
      tax: "1200.00",
      computation: cgtComputation("6000.00", "1200.00"),
    },
    total_liability: "11896.85",
    tax_paid: [
      { key: "paye:a", label: "PAYE tax deducted by Acme Ltd", amount: "9000.00" },
      { key: "earlier_years_underpaid_in_code", label: "Less: PAYE collected for earlier years through the tax code", amount: "-200.00" },
      { key: "tax_deducted_at_source", label: "Tax deducted at source on other income", amount: "50.00" },
      { key: "payments_on_account_paid", label: "Payments on account already made", amount: "300.00" },
    ],
    total_paid: "9150.00",
    balance: "2746.85",
    outcome: "due",
    balance_due_by: "2027-01-31",
    warnings: ["Made-up warning"],
  }
}
