//! Response types for `GET /api/tax/liability/:tax_year` (plan 32). Money is a
//! decimal string everywhere; the TypeScript bindings are generated from here.

use rust_decimal::Decimal;
use serde::Serialize;
use ts_rs::TS;

use crate::model::TaxComputation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum LiabilitySource {
    Employment,
    SelfEmployment,
    Interest,
    Dividends,
    Donations,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum LiabilityTreatment {
    NonSavings,
    Savings,
    Dividends,
    Relief,
    Excluded,
    Info,
}

/// One figure that fed the computation, or was deliberately left out of it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct LiabilityItem {
    pub key: String,
    pub label: String,
    pub source: LiabilitySource,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_id: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub amount: Decimal,
    pub treatment: LiabilityTreatment,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct IncomeTotals {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub non_savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub dividends: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total_income: Decimal,
}

/// Gift Aid: the net gift, its grossed-up value, and how far it widens the
/// basic and higher rate limits (the same as the gross).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct GiftAidFigures {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub net_paid: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub gross: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub band_extension: Decimal,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PersonalAllowanceFigures {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub standard: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub reduction: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub available: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub against_non_savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub against_savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub against_dividends: Decimal,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct TaxableFigures {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub non_savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub savings: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub dividends: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total: Decimal,
}

/// The band limits on taxable income, already widened by Gift Aid.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct BandLimits {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub basic_rate_limit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub higher_rate_limit: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum SliceIncomeType {
    NonSavings,
    Savings,
    Dividends,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum SliceBand {
    Starting,
    PersonalSavings,
    DividendAllowance,
    Basic,
    Higher,
    Additional,
}

/// One slice of taxable income charged at one rate. Nil-rate slices are
/// included because they still use up band space.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct TaxSlice {
    pub income_type: SliceIncomeType,
    pub band: SliceBand,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub amount: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub tax: Decimal,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct Class4Nic {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub profits: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub main_amount: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub main_rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub additional_amount: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub additional_rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum CgtStatus {
    Computed,
    Unavailable,
    None,
}

/// CGT as the liability sees it. `derived_headroom` is the unused basic-rate
/// band worked out here; `stored_headroom` is what the CGT report uses.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct CgtLiability {
    pub status: CgtStatus,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub derived_headroom: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub stored_headroom: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub computation: Option<TaxComputation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub tax: Decimal,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct TaxPaidLine {
    pub key: String,
    pub label: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub amount: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum LiabilityOutcome {
    Due,
    Refund,
    Nil,
}

/// Payments on account for the following year. Information only: they are not
/// part of the balance.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PaymentsOnAccount {
    pub required: bool,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub relevant_amount: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub each: Decimal,
    pub due_dates: Vec<String>,
    pub reason: String,
}

/// Employer student loan deductions, shown for information and not part of the
/// liability or the balance.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct StudentLoanInfo {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub deducted_by_employer: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub postgraduate_deducted_by_employer: Decimal,
    pub note: String,
}

/// A statutory parameter used, with either `amount` or `rate` set.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ParameterLine {
    pub key: String,
    pub label: String,
    #[serde(
        default,
        with = "rust_decimal::serde::str_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional, type = "string")]
    pub amount: Option<Decimal>,
    #[serde(
        default,
        with = "rust_decimal::serde::str_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional, type = "string")]
    pub rate: Option<Decimal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Income,
    Subtotal,
    Deduction,
    Tax,
    Total,
    Info,
}

/// One line of the plain-English working, in the order it is read.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ComputationStep {
    pub key: String,
    pub label: String,
    #[serde(
        default,
        with = "rust_decimal::serde::str_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[ts(optional, type = "string")]
    pub amount: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
    pub kind: StepKind,
}

/// The whole self-assessment bill for one profile and tax year.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct TaxLiability {
    pub tax_year: String,
    pub profile_id: String,
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub items: Vec<LiabilityItem>,
    pub totals: IncomeTotals,
    pub gift_aid: GiftAidFigures,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub adjusted_net_income: Decimal,
    pub personal_allowance: PersonalAllowanceFigures,
    pub taxable: TaxableFigures,
    pub limits: BandLimits,
    pub slices: Vec<TaxSlice>,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub income_tax: Decimal,
    pub class4: Option<Class4Nic>,
    pub cgt: CgtLiability,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total_liability: Decimal,
    pub tax_paid: Vec<TaxPaidLine>,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total_paid: Decimal,
    /// Positive: due. Negative: a refund. Zero: nil.
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub balance: Decimal,
    pub outcome: LiabilityOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub balance_due_by: Option<String>,
    pub payments_on_account: PaymentsOnAccount,
    pub student_loan: StudentLoanInfo,
    pub parameters: Vec<ParameterLine>,
    pub steps: Vec<ComputationStep>,
    pub warnings: Vec<String>,
}
