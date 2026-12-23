//! Reads everything the liability computation needs from the database and the
//! tax-year summary. Takes `&Db`, so the request locks once.

use rust_decimal::Decimal;

use crate::income::line_types::TRADING_ALLOWANCE;
use crate::income::summary::compute_tax_year_summary;
use crate::liability::LiabilityError;
use crate::liability::compute::Gathered;
use crate::liability::params::IncomeTaxParams;
use crate::liability::types::{LiabilityItem, LiabilitySource, LiabilityTreatment, TaxPaidLine};
use crate::model::{IncomeCheckStatus, IncomeSourceType};
use crate::server::routes::capital_gains::disposals_for_profile;
use crate::storage::db::Db;
use crate::util::fx::FxRateMap;
use crate::util::tax_year::TaxYear;

const ZERO: Decimal = Decimal::ZERO;

fn item(
    key: String,
    label: String,
    source: LiabilitySource,
    source_id: Option<&str>,
    amount: Decimal,
    treatment: LiabilityTreatment,
    note: Option<&str>,
) -> LiabilityItem {
    LiabilityItem {
        key,
        label,
        source,
        source_id: source_id.map(str::to_string),
        amount,
        treatment,
        note: note.map(str::to_string),
    }
}

fn split_share(amount: Decimal, share_of: u32) -> Decimal {
    if share_of > 1 {
        (amount / Decimal::from(share_of)).round_dp(2)
    } else {
        amount
    }
}

/// Per-account taxable and excluded totals of the inflows of two category types.
fn account_inflows(
    db: &Db,
    profile_id: &str,
    year: &TaxYear,
    fx: &FxRateMap,
    taxable_type: &str,
    excluded_type: &str,
) -> anyhow::Result<Vec<(String, String, Decimal, Decimal)>> {
    let legs = db.account_legs_for_profile(
        profile_id,
        year.start,
        year.end,
        &[taxable_type, excluded_type],
    )?;
    let mut rows: Vec<(String, String, Decimal, Decimal)> = Vec::new();
    for leg in legs.into_iter().filter(|l| l.amount > ZERO) {
        let share = split_share(fx.convert(leg.amount, &leg.currency), leg.profile_count);
        let idx = match rows.iter().position(|r| r.0 == leg.account_id) {
            Some(i) => i,
            None => {
                rows.push((leg.account_id.clone(), leg.account_name.clone(), ZERO, ZERO));
                rows.len() - 1
            }
        };
        if leg.category_type == taxable_type {
            rows[idx].2 += share;
        } else {
            rows[idx].3 += share;
        }
    }
    Ok(rows)
}

pub fn gather(
    db: &Db,
    profile_id: &str,
    tax_year: &str,
    fx: &FxRateMap,
) -> Result<(Gathered, IncomeTaxParams), LiabilityError> {
    let year = TaxYear::parse(tax_year)
        .ok_or_else(|| anyhow::anyhow!("tax_year must look like '2024-25', got {tax_year:?}"))?;

    let entries = db.get_tax_config(tax_year)?;
    let params = IncomeTaxParams::resolve(&entries).map_err(LiabilityError::ConfigIncomplete)?;

    let summary = compute_tax_year_summary(db, profile_id, tax_year, fx)?;
    let mut items: Vec<LiabilityItem> = Vec::new();
    let mut warnings: Vec<String> = summary.warnings.clone();
    let mut paye: Vec<TaxPaidLine> = Vec::new();
    let mut student_loan = ZERO;
    let mut postgraduate_loan = ZERO;

    for emp in &summary.employment {
        let id = emp.source_id.as_str();
        items.push(item(
            format!("pay:{id}"),
            format!("Taxable pay from {}", emp.name),
            LiabilitySource::Employment,
            Some(id),
            emp.boxes.pay,
            LiabilityTreatment::NonSavings,
            Some("From the payslips"),
        ));
        if !emp.boxes.tax.is_zero() {
            paye.push(TaxPaidLine {
                key: format!("paye:{id}"),
                label: format!("PAYE tax deducted by {}", emp.name),
                amount: emp.boxes.tax,
            });
        }
        student_loan += emp.boxes.student_loan;
        postgraduate_loan += emp.boxes.postgraduate_loan;

        let info = |key: &str, label: &str, amount: Decimal, treatment, note: &str| {
            item(
                format!("{key}:{id}"),
                format!("{label} ({})", emp.name),
                LiabilitySource::Employment,
                Some(id),
                amount,
                treatment,
                Some(note),
            )
        };
        let shown = &emp.shown;
        let untaxed = shown.gross_pay - emp.boxes.pay;
        if untaxed > ZERO {
            items.push(info(
                "gross_not_taxable",
                "Gross pay not in taxable pay",
                untaxed,
                LiabilityTreatment::Excluded,
                "For example pension salary sacrifice",
            ));
        }
        if shown.employee_ni > ZERO {
            items.push(info(
                "employee_ni",
                "Employee National Insurance",
                shown.employee_ni,
                LiabilityTreatment::Info,
                "Deducted by the employer; not part of this bill",
            ));
        }
        if shown.employee_pension > ZERO {
            items.push(info(
                "employee_pension",
                "Employee pension contributions",
                shown.employee_pension,
                LiabilityTreatment::Info,
                "Not adjusted for here; relief at source is not modelled",
            ));
        }
        if shown.rsu_vest_value > ZERO {
            items.push(info(
                "rsu_vest_value",
                "Share vest value",
                shown.rsu_vest_value,
                LiabilityTreatment::Info,
                "Already inside taxable pay",
            ));
        }
        if shown.net_pay > ZERO {
            items.push(info(
                "net_pay",
                "Net pay",
                shown.net_pay,
                LiabilityTreatment::Info,
                "What was paid into the bank",
            ));
        }

        if let Some(check) = &emp.check {
            if check.status == IncomeCheckStatus::Gap {
                let no_payslips = emp.record_count == 0;
                warnings.push(if no_payslips {
                    format!(
                        "{} has a P60 but no payslips, so its pay and PAYE show as 0. Use Create year-end adjustment to bring the P60 figures in.",
                        emp.name
                    )
                } else {
                    format!(
                        "The P60 for {} differs from the payslip totals (pay by {}, PAYE by {}). The payslips are used. Use Create year-end adjustment to reconcile.",
                        emp.name, check.pay_difference, check.tax_difference
                    )
                });
            }
        }
    }

    let total_expenses: Decimal = summary
        .self_employment
        .iter()
        .map(|se| se.total_expenses)
        .sum();
    let total_turnover: Decimal = summary.self_employment.iter().map(|se| se.turnover).sum();
    let allowance_wins = total_expenses < TRADING_ALLOWANCE;
    let mut profit_total = ZERO;
    for se in &summary.self_employment {
        let id = se.source_id.as_str();
        let profit = (se.turnover - se.total_expenses).max(ZERO);
        profit_total += profit;
        items.push(item(
            format!("profit:{id}"),
            format!("Self-employment profit from {}", se.name),
            LiabilitySource::SelfEmployment,
            Some(id),
            profit,
            LiabilityTreatment::NonSavings,
            Some("Turnover less actual expenses"),
        ));
        if se.turnover < se.total_expenses {
            warnings.push(format!(
                "{} made a trading loss. It counts as 0 profit here and any loss relief is not applied.",
                se.name
            ));
        }
    }
    if allowance_wins && !summary.self_employment.is_empty() {
        let with_allowance = (total_turnover - TRADING_ALLOWANCE).max(ZERO);
        let adjustment = with_allowance - profit_total;
        profit_total = with_allowance;
        if !adjustment.is_zero() {
            items.push(item(
                "trading_allowance".to_string(),
                "Trading allowance instead of actual expenses".to_string(),
                LiabilitySource::SelfEmployment,
                None,
                adjustment,
                LiabilityTreatment::NonSavings,
                Some("One trading allowance per person, shared across all businesses, replaces actual expenses"),
            ));
        }
    }

    for acct in &summary.interest.by_account {
        if !acct.taxable.is_zero() {
            items.push(item(
                format!("interest:{}", acct.account_id),
                format!("Interest on {}", acct.account_name),
                LiabilitySource::Interest,
                Some(&acct.account_id),
                acct.taxable,
                LiabilityTreatment::Savings,
                None,
            ));
        }
        if !acct.non_taxable.is_zero() {
            items.push(item(
                format!("interest_excluded:{}", acct.account_id),
                format!("Tax-free interest on {}", acct.account_name),
                LiabilitySource::Interest,
                Some(&acct.account_id),
                acct.non_taxable,
                LiabilityTreatment::Excluded,
                Some("Tax-free"),
            ));
        }
    }

    let dividends = account_inflows(
        db,
        profile_id,
        &year,
        fx,
        "dividend_taxable",
        "dividend_non_taxable",
    )?;
    for (account_id, account_name, taxable, excluded) in &dividends {
        if !taxable.is_zero() {
            items.push(item(
                format!("dividends:{account_id}"),
                format!("Dividends on {account_name}"),
                LiabilitySource::Dividends,
                Some(account_id),
                *taxable,
                LiabilityTreatment::Dividends,
                None,
            ));
        }
        if !excluded.is_zero() {
            items.push(item(
                format!("dividends_excluded:{account_id}"),
                format!("Tax-free dividends on {account_name}"),
                LiabilitySource::Dividends,
                Some(account_id),
                *excluded,
                LiabilityTreatment::Excluded,
                Some("Tax-free, for example inside an ISA"),
            ));
        }
    }
    if dividends.is_empty() && summary.interest.taxable_total > ZERO {
        warnings.push(
            "No dividend category has any transactions. Dividends recorded as taxable interest are taxed at savings rates; give them a dividend category type to tax them at dividend rates."
                .to_string(),
        );
    }

    let non_taxable_income: Decimal = db
        .account_legs_for_profile(profile_id, year.start, year.end, &["income_non_taxable"])?
        .into_iter()
        .filter(|l| l.amount > ZERO)
        .map(|l| split_share(fx.convert(l.amount, &l.currency), l.profile_count))
        .sum();
    if non_taxable_income > ZERO {
        items.push(item(
            "income_non_taxable".to_string(),
            "Non-taxable income".to_string(),
            LiabilitySource::Other,
            None,
            non_taxable_income,
            LiabilityTreatment::Excluded,
            Some("Refunds, reimbursements and gifts received"),
        ));
    }

    if summary.donations.gift_aid_total > ZERO {
        items.push(item(
            "gift_aid".to_string(),
            "Gift Aid donations (net)".to_string(),
            LiabilitySource::Donations,
            None,
            summary.donations.gift_aid_total,
            LiabilityTreatment::Relief,
            Some("Grossed up in the working"),
        ));
    }
    if summary.donations.non_gift_aid_total > ZERO {
        items.push(item(
            "donations_not_gift_aid".to_string(),
            "Donations not under Gift Aid".to_string(),
            LiabilitySource::Donations,
            None,
            summary.donations.non_gift_aid_total,
            LiabilityTreatment::Excluded,
            Some("No tax relief"),
        ));
    }

    let ignored: Vec<_> = db
        .list_income_sources(Some(profile_id))?
        .into_iter()
        .filter(|s| {
            s.active
                && matches!(
                    s.source_type,
                    IncomeSourceType::Property | IncomeSourceType::Other
                )
        })
        .collect();
    for s in &ignored {
        items.push(item(
            format!("ignored_source:{}", s.id),
            s.name.clone(),
            LiabilitySource::Other,
            Some(&s.id),
            ZERO,
            LiabilityTreatment::Excluded,
            Some("Property and other income is not included"),
        ));
    }
    if !ignored.is_empty() {
        warnings.push(
            "Property and other income sources are not included in this computation.".to_string(),
        );
    }

    let cgt = disposals_for_profile(db, profile_id, year.start, year.end).map_err(|e| e.message());

    let gathered = Gathered {
        tax_year: summary.tax_year.clone(),
        profile_id: profile_id.to_string(),
        start_date: summary.start_date.clone(),
        end_date: summary.end_date.clone(),
        currency: fx.preferred().to_string(),
        items,
        self_employment_profit: (!summary.self_employment.is_empty()).then_some(profit_total),
        paye,
        student_loan,
        postgraduate_loan,
        cgt,
        cgt_entries: entries,
        stored_inputs: db.get_tax_inputs(profile_id, tax_year)?,
        warnings,
    };
    Ok((gathered, params))
}
