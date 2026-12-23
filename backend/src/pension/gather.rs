//! Reads the database, the FX map and the liability engine, then hands the
//! pure computation its facts (plan 33). Everything statutory lives in
//! `params` and the seeded `tax_config` rows; what is settled here is only
//! plumbing plus the income-source chain: a complete user override wins, so
//! the taper can be corrected for partial, wrong or year-to-date payslips;
//! else the liability computation, but only when the year actually has
//! employment or self-employment income; else not assessed with the reason
//! named. Never a silent zero taper.

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{NaiveDateTime, Utc};
use rust_decimal::Decimal;

use crate::liability::types::TaxLiability;
use crate::liability::{LiabilityError, compute_tax_liability};
use crate::model::AccountType;
use crate::pension::compute::{self, Inflow, ResolvedIncome, YearComputation, YearFacts};
use crate::pension::params::PensionParams;
use crate::pension::types::{
    ExcludedTransfers, PensionIncomeSource, PensionInputs, PensionReport, PotAccount, PotFigures,
};
use crate::storage::Db;
use crate::util::fx::FxRateMap;
use crate::util::tax_year::TaxYear;

/// The fact window: the four displayed years plus the three each draws
/// carry-forward from.
const FACT_YEARS: i32 = 7;
/// The displayed rows: the current year plus the previous three.
const DISPLAYED_YEARS: i32 = 4;

pub fn build_report(db: &Db, profile_id: &str, fx: &FxRateMap) -> Result<PensionReport> {
    let today = Utc::now().date_naive();
    let current = TaxYear::for_date(today);

    let window_start = TaxYear::from_start_year(current.start_year - (FACT_YEARS - 1))
        .expect("a tax year six years back is constructible")
        .start;
    let rows = db.pension_inflows_for_profile(profile_id, window_start, current.end)?;
    // One conversion per inflow at its stored date. This is a display
    // aggregate, so a missing historical rate warns and falls back rather
    // than failing the whole report.
    let inflows: Vec<Inflow> = rows
        .iter()
        .map(|r| Inflow {
            date: r.date,
            amount: fx.convert_as_of_stored(r.amount, &r.currency, r.date),
            notes: r.notes.clone(),
        })
        .collect();

    let mut computations: BTreeMap<String, YearComputation> = BTreeMap::new();
    let mut lump_sum_allowance = None;

    for offset in (0..FACT_YEARS).rev() {
        let year = TaxYear::from_start_year(current.start_year - offset)
            .expect("a tax year inside the fact window is constructible");
        let label = year.label();
        let params = PensionParams::resolve(&db.get_tax_config(&label)?);
        if offset == 0 {
            lump_sum_allowance = params.as_ref().ok().map(|p| p.lump_sum_allowance);
        }

        // This year's own input total, split with the same pure functions the
        // year computation runs, so the two totals cannot drift apart.
        let year_rows: Vec<Inflow> = inflows
            .iter()
            .filter(|r| year.contains(r.date))
            .cloned()
            .collect();
        let (input_rows, _) = compute::split_transfers(&year_rows);
        let input_total: Decimal = input_rows.iter().map(|r| r.amount).sum();

        let income = resolve_income(db, profile_id, &label, fx, input_total)?;

        computations.insert(
            label,
            compute::compute_year(YearFacts {
                year,
                today,
                params,
                income,
                inflows: inflows.clone(),
                displayed: offset < DISPLAYED_YEARS,
            }),
        );
    }

    // Carry-forward counts a tax year only if the profile was a member of a
    // registered scheme in or before it (plan 33): a year before the first
    // pension transaction has no allowance to carry. The current year is the
    // target, not a source, so it is exempt from the check.
    let earliest_activity = db.earliest_pension_transaction(profile_id)?;
    let mut excluded_years: Vec<String> = Vec::new();
    for (label, c) in computations.iter_mut() {
        let Some(year) = TaxYear::parse(label) else {
            continue;
        };
        if year.start_year >= current.start_year {
            continue;
        }
        if c.unused.is_some() && earliest_activity.is_none_or(|d| d > year.end) {
            c.unused = None;
            excluded_years.push(year.label());
        }
    }

    let current_comp = computations
        .get(&current.label())
        .expect("the current year is always computed");

    let (_sources, carry_forward) = compute::carry_forward(&computations, current);
    let available = compute::available_now(current_comp, carry_forward);

    let mut warnings = current_comp.warnings.clone();
    // The current year's liability income is year to date: the taper figures
    // move as the year fills in.
    if current_comp.taper.income_source == PensionIncomeSource::Liability {
        warnings.push(format!(
            "income for {} is year to date; the taper may still apply when the full year is in",
            current.label()
        ));
    }
    if let Some(tapered) = current_comp.tapered_allowance {
        warnings.extend(compute::over_contribution_warning(
            &current.label(),
            current_comp.input.total,
            tapered + carry_forward,
        ));
    }
    if !excluded_years.is_empty() {
        warnings.push(format!(
            "carry-forward counts only tax years in which the profile had a pension account; {} had no pension activity and contribute nothing",
            excluded_years.join(", ")
        ));
    }
    // Any window year whose input exceeds its own tapered allowance: the
    // excess consumes carry-forward from earlier years and any remainder is
    // chargeable.
    for c in computations.values() {
        if let Some(tapered) = c.tapered_allowance {
            warnings.extend(compute::excess_input_warning(
                &c.tax_year,
                c.input.total,
                tapered,
            ));
        }
    }
    // Displayed previous years newest first, then the carry-forward source
    // years the display does not show; their not-assessed warnings still
    // explain part of the carry-forward figure.
    for offset in 1..FACT_YEARS {
        let year = TaxYear::from_start_year(current.start_year - offset)
            .expect("a tax year inside the fact window is constructible");
        if let Some(c) = computations.get(&year.label()) {
            warnings.extend(c.warnings.iter().cloned());
        }
    }

    // Union of every year's excluded rows, oldest first, so the list covers
    // the carry-forward source years too.
    let mut excluded_rows = Vec::new();
    for c in computations.values() {
        excluded_rows.extend(c.excluded.iter().cloned());
    }
    let excluded_total: Decimal = excluded_rows.iter().map(|r| r.amount).sum();

    Ok(PensionReport {
        profile_id: profile_id.to_string(),
        currency: fx.preferred().to_string(),
        current_tax_year: current.label(),
        generated_at: Utc::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        lump_sum_allowance,
        pot: build_pot(db, profile_id, fx)?,
        years: compute::assemble_years(&computations, current),
        available_now: available,
        excluded_transfers: ExcludedTransfers {
            total: excluded_total,
            rows: excluded_rows,
        },
        warnings,
    })
}

/// The taper's income source for one year (plan 33 D4). A complete user
/// override wins over the liability, so a user with partial, wrong or
/// year-to-date payslips can correct the taper. Otherwise the liability
/// computation is used, but only when the year actually has employment or
/// self-employment income: a zero-income "success" would report a silent
/// no-taper for a year with no data. When neither applies the year is not
/// assessed, with the reason named. Never a silent zero taper.
fn resolve_income(
    db: &Db,
    profile_id: &str,
    tax_year: &str,
    fx: &FxRateMap,
    input_total: Decimal,
) -> Result<ResolvedIncome> {
    let stored = db.get_pension_inputs(profile_id, tax_year)?;

    // A complete override takes precedence over the liability.
    if let Some(income) = complete_override(stored.as_ref()) {
        return Ok(income);
    }

    match compute_tax_liability(db, profile_id, tax_year, fx) {
        Ok(liability) if has_pay_or_profit(&liability) => {
            // The employee split comes from the payslip lines the liability
            // already surfaced; the two income figures are the s228ZA
            // definitions over the liability's own total income.
            let employee: Decimal = liability
                .items
                .iter()
                .filter(|i| i.key.starts_with("employee_pension:"))
                .map(|i| i.amount)
                .sum();
            let (threshold_income, adjusted_income) =
                compute::liability_income(liability.totals.total_income, input_total);
            Ok(ResolvedIncome::Liability {
                threshold_income,
                adjusted_income,
                employee_pension: employee,
            })
        }
        Ok(_) => Ok(fallback_income(
            stored.as_ref(),
            tax_year,
            format!("no income recorded for {tax_year}"),
        )),
        Err(err) => Ok(fallback_income(
            stored.as_ref(),
            tax_year,
            format!(
                "{}; no pension income override is set for the year",
                unassessed_reason(db, tax_year, &err)?
            ),
        )),
    }
}

/// The user's override when both figures are set, else None. A partial
/// override is not complete and falls through to the liability.
fn complete_override(stored: Option<&PensionInputs>) -> Option<ResolvedIncome> {
    let s = stored?;
    let (adjusted, threshold) = (s.adjusted_income?, s.threshold_income?);
    Some(ResolvedIncome::User {
        threshold_income: threshold,
        adjusted_income: adjusted,
    })
}

/// True when the liability carries employment (`pay:`) or self-employment
/// (`profit:`) income: the year's income is real, not a zero-income success.
fn has_pay_or_profit(liability: &TaxLiability) -> bool {
    liability
        .items
        .iter()
        .any(|i| i.key.starts_with("pay:") || i.key.starts_with("profit:"))
}

/// The fallback when the liability did not compute for the year: the user's
/// overrides when both figures are set, else not assessed with `reason` named.
/// A complete override is handled by the caller, so only a partial one or
/// none reaches here.
fn fallback_income(
    stored: Option<&PensionInputs>,
    tax_year: &str,
    reason: String,
) -> ResolvedIncome {
    let partial = stored
        .map(|s| s.adjusted_income.is_some() ^ s.threshold_income.is_some())
        .unwrap_or(false);
    if partial {
        return ResolvedIncome::NotAssessed {
            reason: format!(
                "the pension income override for {tax_year} sets only one of adjusted and threshold income; both are needed"
            ),
        };
    }
    ResolvedIncome::NotAssessed { reason }
}

/// Why the liability did not compute for the year. A year with no income
/// tax parameters at all (e.g. one before the seed range) gets a short
/// reason rather than the full missing-key list: it is not displayed and
/// does not feed the current year's headline.
fn unassessed_reason(db: &Db, tax_year: &str, err: &LiabilityError) -> Result<String> {
    if let LiabilityError::ConfigIncomplete(_) = err {
        let has_income = db
            .get_tax_config(tax_year)?
            .iter()
            .any(|e| e.kind == "income");
        if !has_income {
            return Ok(format!(
                "income tax parameters for {tax_year} are not configured"
            ));
        }
    }
    Ok(liability_reason(tax_year, err))
}

fn liability_reason(tax_year: &str, err: &LiabilityError) -> String {
    match err {
        LiabilityError::ConfigIncomplete(missing) => format!(
            "the liability computation for {tax_year} lacks income tax parameters ({})",
            missing.join(", ")
        ),
        LiabilityError::Other(e) => {
            format!("the liability computation for {tax_year} failed ({e})")
        }
    }
}

/// The pot (plan 33 D8): the profile's pension accounts with the balances the
/// accounts and portfolio endpoints already compute, the total summed into the
/// report currency at the present rate. Null when the profile has no pension
/// accounts; `value` is null when none of them has a balance.
fn build_pot(db: &Db, profile_id: &str, fx: &FxRateMap) -> Result<Option<PotFigures>> {
    let accounts = db.get_accounts(Some(profile_id))?;
    let mut rows = Vec::new();
    let mut total = Decimal::ZERO;
    let mut any_balance = false;
    let mut earliest: Option<NaiveDateTime> = None;

    for a in &accounts {
        if a.account_type != AccountType::Pension {
            continue;
        }
        let value = a.balance.map(|b| fx.convert(b, &a.currency));
        if let Some(converted) = value {
            any_balance = true;
            total += converted;
            if let Some(date) = a.balance_date {
                earliest = Some(match earliest {
                    Some(e) => e.min(date),
                    None => date,
                });
            }
        }
        rows.push(PotAccount {
            account_id: a.id.clone(),
            name: a.name.clone(),
            value,
            currency: a.currency.clone(),
        });
    }
    if rows.is_empty() {
        return Ok(None);
    }

    Ok(Some(PotFigures {
        value: any_balance.then_some(total),
        as_of: earliest.map(|d| d.format("%Y-%m-%d").to_string()),
        accounts: rows,
    }))
}
