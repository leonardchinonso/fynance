//! Response types for `GET /api/pension/report` and `PUT /api/pension/inputs`
//! (plan 33). Money is a decimal string everywhere; the TypeScript bindings
//! are generated from here.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where the taper's income figures came from. `none` means the taper was not
/// assessed: the standard allowance is shown and a warning says so. Named
/// `Pension`-prefixed because the bindings directory already carries an
/// unrelated `IncomeSource` (the income feature's payslip source).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum PensionIncomeSource {
    Liability,
    User,
    None,
}

/// The high-income taper working for one year. `threshold_income` and
/// `adjusted_income` are null when the taper was not assessed; `reduction`
/// is "0" when the taper does not apply.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct TaperInfo {
    pub applies: bool,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub threshold_income: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub adjusted_income: Option<Decimal>,
    pub income_source: PensionIncomeSource,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub reduction: Decimal,
}

/// One month's pension input, `YYYY-MM`. Oldest first. The current year's
/// list runs from the start of the tax year to the current month with zeros
/// filled in, so export gaps show as gaps; past years list only months with
/// data.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct MonthAmount {
    pub month: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub amount: Decimal,
}

/// Money into the pension accounts for one year (plan 33 D2), less transfers
/// noted as transfer-in. `employee` and `employer` split the total from the
/// payslip's employee pension figure and are null when the liability did not
/// compute for the year; the employee figure is never added to the input.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct InputFigures {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub employee: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub employer: Option<Decimal>,
    pub months: Vec<MonthAmount>,
}

/// One carry-forward source year: its unused allowance, or null when that
/// year has no pension parameters and the unused figure cannot be computed.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct CarryForwardSource {
    pub tax_year: String,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub unused: Option<Decimal>,
}

/// The annual allowance position for one tax year.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PensionYearReport {
    pub tax_year: String,
    /// The standard annual allowance, null when the year has no pension
    /// parameters.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub allowance: Option<Decimal>,
    /// The allowance after the taper. Equals the standard allowance when the
    /// taper was not assessed (a warning says so); null when the year has no
    /// pension parameters.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub tapered_allowance: Option<Decimal>,
    pub taper: TaperInfo,
    pub input: InputFigures,
    /// max(0, tapered allowance - input), null when the year has no pension
    /// parameters.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub unused: Option<Decimal>,
    /// The previous three years, oldest first.
    pub carry_forward_from: Vec<CarryForwardSource>,
    /// The sum of the above; years without parameters contribute nothing and
    /// their null entry is the signal.
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub carry_forward_available: Decimal,
}

/// One pension account's pot contribution: its latest carried-forward
/// balance in its own currency, null when the account has no holdings.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PotAccount {
    pub account_id: String,
    pub name: String,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub value: Option<Decimal>,
    pub currency: String,
}

/// The pot: the profile's pension accounts with their latest balances (the
/// same helper the accounts and portfolio endpoints use). `value` is the
/// sum in the report currency; `as_of` is the earliest balance date behind
/// it, so the total is never claimed fresher than its oldest account. Null
/// when the profile has no pension accounts, or when no account has a
/// balance.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PotFigures {
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub value: Option<Decimal>,
    #[ts(type = "string | null")]
    pub as_of: Option<String>,
    pub accounts: Vec<PotAccount>,
}

/// What is free to contribute right now: this year's unused allowance, the
/// carry-forward from the previous three years, and the total. The total is
/// max(0, tapered allowance + carry-forward - input), so an over-contribution
/// eats the carry-forward first and the total floors at zero. Null when the
/// current year has no pension parameters.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct AvailableNow {
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub this_year_unused: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub carry_forward: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub total: Option<Decimal>,
}

/// An inflow excluded from input because its notes mark it as a transfer-in
/// (plan 33 D2). Listed so nothing is hidden: a mis-note shows up here as a
/// wrong excluded list, not silence.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ExcludedTransferRow {
    /// `YYYY-MM-DD`.
    pub date: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub amount: Decimal,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ExcludedTransfers {
    #[serde(with = "rust_decimal::serde::str")]
    #[ts(type = "string")]
    pub total: Decimal,
    pub rows: Vec<ExcludedTransferRow>,
}

/// The whole pension report for one profile: the annual allowance position
/// per tax year with the taper and carry-forward, what is free right now,
/// the excluded transfers, and the pot. England, Wales and Northern Ireland
/// rules; the excess-contribution charge is not computed (plan 33 D14).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PensionReport {
    pub profile_id: String,
    /// The preferred currency every converted amount is in.
    pub currency: String,
    pub current_tax_year: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS`.
    pub generated_at: String,
    /// The current year's lump sum allowance (maximum tax-free cash), null
    /// when the current year has no pension parameters.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub lump_sum_allowance: Option<Decimal>,
    pub pot: Option<PotFigures>,
    /// Current year first, then the previous three, newest first.
    pub years: Vec<PensionYearReport>,
    pub available_now: AvailableNow,
    pub excluded_transfers: ExcludedTransfers,
    pub warnings: Vec<String>,
}

/// One profile's pension income overrides for a tax year: the user-entered
/// adjusted and threshold income the taper falls back to when the liability
/// computation fails for the year. NULL means not set.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PensionInputs {
    pub profile_id: String,
    /// `YYYY-YY`, e.g. `2024-25`.
    pub tax_year: String,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub adjusted_income: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub threshold_income: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// Request body for `PUT /api/pension/inputs`. The body replaces the stored
/// row: a field that is absent or null is stored as NULL (no override), so
/// sending both figures keeps both and sending one null clears it.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct PutPensionInputsPayload {
    pub profile_id: String,
    pub tax_year: String,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub adjusted_income: Option<Decimal>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[ts(type = "string | null")]
    pub threshold_income: Option<Decimal>,
}
