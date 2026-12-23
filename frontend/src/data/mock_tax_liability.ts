import type { TaxLiability } from "@/bindings/TaxLiability"
import { absMoney, isPositiveMoney, scaleMoney, subMoney, toCents } from "@/lib/money"

// Synthetic fixture for mock mode with internally consistent made-up figures.
// It does not match the mock payslips. `earlierYears` is the tax_inputs amount of PAYE
// collected for earlier years, taken off the PAYE credited as the backend does.
export function mockTaxLiability(taxYear: string, profileId: string, earlierYears = "0"): TaxLiability {
  const startYear = Number(taxYear.slice(0, 4))
  const hasEarlierYears = isPositiveMoney(earlierYears)
  const totalPaid = subMoney("5400.00", earlierYears)
  const balance = subMoney("5526.00", totalPaid)
  const poaRequired = toCents(balance) >= 100000 && toCents(totalPaid) * 5 <= toCents("5526.00") * 4
  const earlierYearsLabel = "Less: PAYE collected for earlier years through the tax code"
  return {
    tax_year: taxYear,
    profile_id: profileId,
    start_date: `${startYear}-04-06`,
    end_date: `${startYear + 1}-04-05`,
    currency: "GBP",
    items: [
      { key: "employment_pay", label: "Acme Ltd: taxable pay", source: "employment", amount: "40000.00", treatment: "non_savings" },
      { key: "interest_taxable", label: "Taxable interest", source: "interest", amount: "1200.00", treatment: "savings" },
      { key: "interest_isa", label: "Tax-free interest (ISA)", source: "interest", amount: "300.00", treatment: "excluded", note: "Tax-free interest is not part of taxable income." },
      { key: "employer_student_loan", label: "Acme Ltd: student loan deducted", source: "employment", amount: "900.00", treatment: "info", note: "Settled through payroll, not this return." },
    ],
    totals: { non_savings: "40000.00", savings: "1200.00", dividends: "0.00", total_income: "41200.00" },
    gift_aid: { net_paid: "0.00", gross: "0.00", band_extension: "0.00" },
    adjusted_net_income: "41200.00",
    personal_allowance: {
      standard: "12570.00", reduction: "0.00", available: "12570.00",
      against_non_savings: "12570.00", against_savings: "0.00", against_dividends: "0.00",
    },
    taxable: { non_savings: "27430.00", savings: "1200.00", dividends: "0.00", total: "28630.00" },
    limits: { basic_rate_limit: "37700.00", higher_rate_limit: "125140.00" },
    slices: [
      { income_type: "non_savings", band: "basic", amount: "27430.00", rate: "0.20", tax: "5486.00" },
      { income_type: "savings", band: "personal_savings", amount: "1000.00", rate: "0.00", tax: "0.00" },
      { income_type: "savings", band: "basic", amount: "200.00", rate: "0.20", tax: "40.00" },
    ],
    income_tax: "5526.00",
    class4: null,
    cgt: { status: "none", derived_headroom: "9070.00", stored_headroom: "0.00", tax: "0.00" },
    total_liability: "5526.00",
    tax_paid: [
      { key: "paye", label: "Tax deducted through PAYE", amount: "5400.00" },
      ...(hasEarlierYears
        ? [{ key: "earlier_years_underpaid_in_code", label: earlierYearsLabel, amount: subMoney("0", earlierYears) }]
        : []),
    ],
    total_paid: totalPaid,
    balance,
    outcome: "due",
    balance_due_by: `${startYear + 2}-01-31`,
    payments_on_account: {
      required: poaRequired,
      relevant_amount: balance,
      each: poaRequired ? scaleMoney(balance, 0.5) : "0.00",
      due_dates: poaRequired ? [`${startYear + 2}-01-31`, `${startYear + 2}-07-31`] : [],
      reason: poaRequired
        ? "The part of the bill not taken at source is 1,000.00 or more and no more than 80% of the income tax was taken at source, so payments on account are normally due for the next year."
        : "The part of the bill not taken at source is under 1,000.00.",
    },
    student_loan: {
      deducted_by_employer: "900.00", postgraduate_deducted_by_employer: "0.00",
      note: "Employer deductions are shown for information and are not part of the balance.",
    },
    parameters: [
      { key: "personal_allowance", label: "Personal allowance", amount: "12570.00" },
      { key: "basic_rate_limit", label: "Basic rate band", amount: "37700.00" },
      { key: "basic_rate", label: "Basic rate", rate: "0.20" },
      { key: "psa_basic", label: "Personal savings allowance (basic rate)", amount: "1000.00" },
    ],
    steps: [
      { key: "employment", label: "Employment income", amount: "40000.00", kind: "income" },
      { key: "interest", label: "Taxable interest", amount: "1200.00", kind: "income" },
      { key: "total_income", label: "Total income", amount: "41200.00", kind: "subtotal" },
      { key: "personal_allowance_available", label: "Personal allowance available", amount: "12570.00", kind: "subtotal" },
      { key: "taxable_income", label: "Taxable income after the personal allowance", amount: "28630.00", kind: "subtotal" },
      { key: "income_tax", label: "Income tax", amount: "5526.00", kind: "tax" },
      { key: "total_liability", label: "Total liability", amount: "5526.00", kind: "total" },
      { key: "paid:paye", label: "Tax deducted through PAYE", amount: "5400.00", kind: "deduction" },
      ...(hasEarlierYears
        ? [{
            key: "paid:earlier_years_underpaid_in_code",
            label: earlierYearsLabel,
            amount: absMoney(earlierYears),
            detail: "Taken off the PAYE above, so it is not credited against this year's bill",
            kind: "deduction" as const,
          }]
        : []),
      { key: "total_paid", label: "Total already paid", amount: totalPaid, kind: "subtotal" },
      { key: "balance", label: "Balance to pay", amount: balance, kind: "total" },
    ],
    warnings: [],
  }
}
