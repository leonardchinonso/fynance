//! Pure pension arithmetic (plan 33): the transfer split, monthly
//! aggregation, the taper, carry-forward and the year assembly. No database
//! access; `gather` reads and converts, this computes.
//!
//! The taper's income figures follow FA 2004 s228ZA(4)-(5): adjusted income
//! is net income plus the pension input; threshold income is net income less
//! relief-at-source contributions with post-2015 salary sacrifice added back
//! (it is NOT "net income less member contributions"). Gift aid features in
//! neither figure. Net-pay taxable pay already excludes the employee
//! contribution, so it is not deducted again here; relief at source and salary
//! sacrifice are not modelled (plan 33 D14). Sources for the seeded figures:
//! `db/sql/schema.sql`, pension block.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::pension::params::PensionParams;
use crate::pension::types::{
    AvailableNow, CarryForwardSource, ExcludedTransferRow, InputFigures, MonthAmount,
    PensionIncomeSource, PensionYearReport, TaperInfo,
};
use crate::util::tax_year::TaxYear;

/// One money-into-pension row, already converted to the report currency.
#[derive(Debug, Clone)]
pub struct Inflow {
    pub date: NaiveDate,
    pub amount: Decimal,
    pub notes: Option<String>,
}

/// Where the taper's income figures came from, resolved by gather.
#[derive(Debug, Clone)]
pub enum ResolvedIncome {
    /// From a computed liability: the two income figures plus the payslip's
    /// employee pension line, which splits the input but is never added to it.
    Liability {
        threshold_income: Decimal,
        adjusted_income: Decimal,
        employee_pension: Decimal,
    },
    /// From the user's overrides in `pension_inputs`; both figures set.
    User {
        threshold_income: Decimal,
        adjusted_income: Decimal,
    },
    /// Neither source available; `reason` names why, for the warning.
    NotAssessed { reason: String },
}

/// Everything gather knows about one year before computing.
pub struct YearFacts {
    pub year: TaxYear,
    /// The report date; decides which year is "current" and how far the
    /// current year's month list is zero-filled.
    pub today: NaiveDate,
    /// The year's pension parameters, or the catalogue keys that are missing.
    pub params: Result<PensionParams, Vec<String>>,
    pub income: ResolvedIncome,
    /// Every inflow row in the gather window, any year; [`compute_year`]
    /// keeps its own year's rows.
    pub inflows: Vec<Inflow>,
    /// Whether the year is one of the report's displayed rows. Only a
    /// displayed year warns about missing parameters; a carry-forward source
    /// year's nulls are the signal.
    pub displayed: bool,
}

/// One year, computed: ready to display, and its `unused` feeds the
/// following years' carry-forward.
pub struct YearComputation {
    pub tax_year: String,
    pub allowance: Option<Decimal>,
    pub tapered_allowance: Option<Decimal>,
    pub taper: TaperInfo,
    pub input: InputFigures,
    pub unused: Option<Decimal>,
    /// The year's excluded transfer-ins, oldest first.
    pub excluded: Vec<ExcludedTransferRow>,
    pub warnings: Vec<String>,
}

/// True when a transaction's notes mark it as a transfer-in (plan 33 D2).
pub fn is_transfer_in(notes: Option<&str>) -> bool {
    notes.is_some_and(|n| {
        let lower = n.to_lowercase();
        lower.contains("transfer-in") || lower.contains("transfer in")
    })
}

/// Split rows into pension input and excluded transfer-ins, each in date
/// order. The excluded rows carry their note so a mis-note shows up as a
/// wrong excluded list rather than silence.
pub fn split_transfers(rows: &[Inflow]) -> (Vec<Inflow>, Vec<ExcludedTransferRow>) {
    let mut input = Vec::new();
    let mut excluded = Vec::new();
    for r in rows {
        if is_transfer_in(r.notes.as_deref()) {
            excluded.push(ExcludedTransferRow {
                date: r.date.format("%Y-%m-%d").to_string(),
                amount: r.amount,
                note: r.notes.clone().unwrap_or_default(),
            });
        } else {
            input.push(r.clone());
        }
    }
    (input, excluded)
}

/// The taper's two income figures from a computed liability:
/// (threshold income, adjusted income). Threshold income is the liability's
/// total income: under a net pay arrangement the employee contribution has
/// already left it, and the statute's relief-at-source deduction and salary
/// sacrifice add-back are not modelled. The pension input goes on the
/// adjusted figure.
pub fn liability_income(total_income: Decimal, input_total: Decimal) -> (Decimal, Decimal) {
    (total_income, total_income + input_total)
}

/// The taper working for one year (plan 33 D5): does it apply, the reduction
/// in whole pounds, and the tapered allowance. Not assessed means no taper
/// and the standard allowance.
pub fn taper_working(params: &PensionParams, income: &ResolvedIncome) -> (bool, Decimal, Decimal) {
    let (threshold, adjusted) = match income {
        ResolvedIncome::NotAssessed { .. } => {
            return (false, Decimal::ZERO, params.annual_allowance);
        }
        ResolvedIncome::Liability {
            threshold_income,
            adjusted_income,
            ..
        } => (*threshold_income, *adjusted_income),
        ResolvedIncome::User {
            threshold_income,
            adjusted_income,
        } => (*threshold_income, *adjusted_income),
    };

    let applies =
        threshold > params.taper_threshold_income && adjusted > params.taper_threshold_adjusted;
    if !applies {
        return (false, Decimal::ZERO, params.annual_allowance);
    }
    let excess = adjusted - params.taper_threshold_adjusted;
    // £1 of allowance per £2 of excess, rounded down to whole pounds, so the
    // allowance never drops below the year's minimum.
    let reduction = (params.taper_rate * excess).floor();
    let tapered = (params.annual_allowance - reduction).max(params.taper_minimum_allowance);
    (true, reduction, tapered)
}

/// Compute one year from gather's facts.
pub fn compute_year(facts: YearFacts) -> YearComputation {
    let YearFacts {
        year,
        today,
        params,
        income,
        inflows,
        displayed,
    } = facts;
    let mut warnings = Vec::new();

    let year_rows: Vec<Inflow> = inflows
        .iter()
        .filter(|r| year.contains(r.date))
        .cloned()
        .collect();
    let (input_rows, excluded) = split_transfers(&year_rows);
    let input_total: Decimal = input_rows.iter().map(|r| r.amount).sum();

    let current = year.contains(today);
    let (months, zero_months) = monthly_input(&year, &input_rows, current, today);
    if current && input_total > Decimal::ZERO && !zero_months.is_empty() {
        warnings.push(format!(
            "no contribution recorded in {} for {}; shown as zero months",
            year.label(),
            zero_months.join(", ")
        ));
    }

    // The employee figure splits the input for display (plan 33 D3) but is
    // never added to it: it is already inside the inflow total when the
    // contribution reached the pension account as a transaction.
    let employee = match &income {
        ResolvedIncome::Liability {
            employee_pension, ..
        } => Some(*employee_pension),
        ResolvedIncome::User { .. } | ResolvedIncome::NotAssessed { .. } => None,
    };
    let employer = employee.map(|e| (input_total - e).max(Decimal::ZERO));
    let input = InputFigures {
        total: input_total,
        employee,
        employer,
        months,
    };

    let (threshold, adjusted, source) = income_figures(&income);

    let params = match params {
        Ok(p) => p,
        Err(missing) => {
            if displayed {
                warnings.push(format!(
                    "pension parameters for {} are missing: {}; no allowance is shown for the year",
                    year.label(),
                    missing.join(", ")
                ));
            }
            return YearComputation {
                tax_year: year.label(),
                allowance: None,
                tapered_allowance: None,
                taper: TaperInfo {
                    applies: false,
                    threshold_income: threshold,
                    adjusted_income: adjusted,
                    income_source: source,
                    reduction: Decimal::ZERO,
                },
                input,
                unused: None,
                excluded,
                warnings,
            };
        }
    };

    let (applies, reduction, tapered) = taper_working(&params, &income);
    if let ResolvedIncome::NotAssessed { reason } = &income {
        warnings.push(format!(
            "income for {} was not assessed ({reason}); no taper applied and the standard allowance is shown",
            year.label()
        ));
    }
    let unused = (tapered - input_total).max(Decimal::ZERO);

    YearComputation {
        tax_year: year.label(),
        allowance: Some(params.annual_allowance),
        tapered_allowance: Some(tapered),
        taper: TaperInfo {
            applies,
            threshold_income: threshold,
            adjusted_income: adjusted,
            income_source: source,
            reduction,
        },
        input,
        unused: Some(unused),
        excluded,
        warnings,
    }
}

/// The three years before `target`, oldest first: each year's unused
/// allowance (null when that year has no pension parameters) and their sum.
///
/// A year whose input exceeded its own tapered allowance consumed carry-forward
/// from the three years before it, so what a source year still has to give is
/// what remains after those excesses, processed oldest year first. A year
/// outside the computations contributes nothing; its null entry is the signal.
pub fn carry_forward(
    computations: &BTreeMap<String, YearComputation>,
    target: TaxYear,
) -> (Vec<CarryForwardSource>, Decimal) {
    // Each past year's unused allowance as it stands, then reduced by the
    // excesses of the years that came after it. Keyed by label, which sorts
    // chronologically, so iteration is oldest first.
    let mut remaining: BTreeMap<String, Decimal> = BTreeMap::new();

    for (label, comp) in computations {
        let year = match TaxYear::parse(label) {
            Some(y) => y,
            None => continue,
        };
        if year.start_year >= target.start_year {
            continue;
        }
        if let Some(tapered) = comp.tapered_allowance {
            let mut excess = comp.input.total - tapered;
            if excess < Decimal::ZERO {
                excess = Decimal::ZERO;
            }
            // The excess is covered by the three years before it, oldest first.
            for offset in (1..=3i32).rev() {
                if excess <= Decimal::ZERO {
                    break;
                }
                let Some(prior) = TaxYear::from_start_year(year.start_year - offset) else {
                    continue;
                };
                if let Some(have) = remaining.get(&prior.label()).copied() {
                    let take = have.min(excess);
                    remaining.insert(prior.label(), have - take);
                    excess -= take;
                }
            }
        }
        if let Some(unused) = comp.unused {
            remaining.insert(label.clone(), unused);
        }
    }

    let mut sources = Vec::with_capacity(3);
    let mut sum = Decimal::ZERO;
    for offset in (1..=3i32).rev() {
        let year = TaxYear::from_start_year(target.start_year - offset)
            .expect("a tax year within three years of a real one is constructible");
        let unused = remaining.get(&year.label()).copied();
        sum += unused.unwrap_or_default();
        sources.push(CarryForwardSource {
            tax_year: year.label(),
            unused,
        });
    }
    (sources, sum)
}

/// What is free to contribute now (plan 33 D7). The total eats the
/// carry-forward after this year's own headroom and floors at zero, so an
/// over-contribution reads as zero, never as a negative "free" figure.
pub fn available_now(current: &YearComputation, carry_forward: Decimal) -> AvailableNow {
    let total = current
        .tapered_allowance
        .map(|tapered| (tapered + carry_forward - current.input.total).max(Decimal::ZERO));
    AvailableNow {
        this_year_unused: current.unused,
        carry_forward,
        total,
    }
}

/// The D7 warning when input exceeds the tapered allowance plus the
/// carry-forward. The charge itself is out of scope (D14) and not computed.
pub fn over_contribution_warning(
    tax_year: &str,
    input_total: Decimal,
    headroom: Decimal,
) -> Option<String> {
    (input_total > headroom).then(|| {
        format!(
            "input for {tax_year} ({input_total}) exceeds the tapered allowance plus carry-forward ({headroom}); the excess-contribution charge is not computed"
        )
    })
}

/// The warning when a window year's input exceeds its own tapered allowance:
/// the excess consumes carry-forward from earlier years and any remainder is
/// chargeable. The charge itself is out of scope (D14) and not computed.
pub fn excess_input_warning(
    tax_year: &str,
    input_total: Decimal,
    tapered: Decimal,
) -> Option<String> {
    (input_total > tapered).then(|| {
        format!(
            "input for {tax_year} ({input_total}) exceeds its tapered allowance ({tapered}); the excess uses carry-forward from earlier years and any remainder is chargeable, which is not computed"
        )
    })
}

/// The report's year list: the current year first, then the three previous,
/// newest first, each carrying its own carry-forward breakdown. Every
/// displayed year must be in `computations`; a missing one is a gather bug,
/// not a silent gap.
pub fn assemble_years(
    computations: &BTreeMap<String, YearComputation>,
    current: TaxYear,
) -> Vec<PensionYearReport> {
    (0..4i32)
        .map(|offset| {
            let year = TaxYear::from_start_year(current.start_year - offset)
                .expect("a displayed tax year is constructible");
            let c = computations
                .get(&year.label())
                .unwrap_or_else(|| panic!("{} was not computed", year.label()));
            let (carry_forward_from, carry_forward_available) = carry_forward(computations, year);
            PensionYearReport {
                tax_year: c.tax_year.clone(),
                allowance: c.allowance,
                tapered_allowance: c.tapered_allowance,
                taper: c.taper.clone(),
                input: c.input.clone(),
                unused: c.unused,
                carry_forward_from,
                carry_forward_available,
            }
        })
        .collect()
}

fn income_figures(
    income: &ResolvedIncome,
) -> (Option<Decimal>, Option<Decimal>, PensionIncomeSource) {
    match income {
        ResolvedIncome::Liability {
            threshold_income,
            adjusted_income,
            ..
        } => (
            Some(*threshold_income),
            Some(*adjusted_income),
            PensionIncomeSource::Liability,
        ),
        ResolvedIncome::User {
            threshold_income,
            adjusted_income,
        } => (
            Some(*threshold_income),
            Some(*adjusted_income),
            PensionIncomeSource::User,
        ),
        ResolvedIncome::NotAssessed { .. } => (None, None, PensionIncomeSource::None),
    }
}

/// One year's months of input, oldest first. The current year runs from the
/// year's first month to today's month with zeros filled in, so export gaps
/// show as gaps; a past year lists only the months with data. Data months
/// beyond today (a future-dated row) still show. Returns the months and the
/// zero months inside the fill range, for the gap warning.
fn monthly_input(
    year: &TaxYear,
    rows: &[Inflow],
    current: bool,
    today: NaiveDate,
) -> (Vec<MonthAmount>, Vec<String>) {
    let mut by_month: BTreeMap<(i32, u32), Decimal> = BTreeMap::new();
    for r in rows {
        *by_month.entry((r.date.year(), r.date.month())).or_default() += r.amount;
    }

    let mut months = Vec::new();
    let mut zero_months = Vec::new();
    if !current {
        for (key, amount) in by_month {
            months.push(MonthAmount {
                month: fmt_month(key),
                amount,
            });
        }
        return (months, zero_months);
    }

    let today_key = (today.year(), today.month());
    let mut cursor = (year.start.year(), year.start.month());
    while cursor <= today_key {
        match by_month.get(&cursor) {
            Some(amount) => months.push(MonthAmount {
                month: fmt_month(cursor),
                amount: *amount,
            }),
            None => {
                zero_months.push(fmt_month(cursor));
                months.push(MonthAmount {
                    month: fmt_month(cursor),
                    amount: Decimal::ZERO,
                });
            }
        }
        cursor = next_month(cursor);
    }
    for (key, amount) in by_month {
        if key > today_key {
            months.push(MonthAmount {
                month: fmt_month(key),
                amount,
            });
        }
    }
    (months, zero_months)
}

fn fmt_month(key: (i32, u32)) -> String {
    format!("{:04}-{:02}", key.0, key.1)
}

fn next_month(key: (i32, u32)) -> (i32, u32) {
    if key.1 == 12 {
        (key.0 + 1, 1)
    } else {
        (key.0, key.1 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn date(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn params() -> PensionParams {
        PensionParams {
            annual_allowance: d("60000"),
            taper_threshold_income: d("200000"),
            taper_threshold_adjusted: d("260000"),
            taper_rate: d("0.5"),
            taper_minimum_allowance: d("10000"),
            lump_sum_allowance: d("268275"),
        }
    }

    fn inflow(y: i32, m: u32, day: u32, amount: &str, notes: Option<&str>) -> Inflow {
        Inflow {
            date: date(y, m, day),
            amount: d(amount),
            notes: notes.map(str::to_string),
        }
    }

    fn facts(
        year_label: &str,
        today: &str,
        params: Result<PensionParams, Vec<String>>,
        income: ResolvedIncome,
        inflows: Vec<Inflow>,
        displayed: bool,
    ) -> YearFacts {
        YearFacts {
            year: TaxYear::parse(year_label).unwrap(),
            today: NaiveDate::parse_from_str(today, "%Y-%m-%d").unwrap(),
            params,
            income,
            inflows,
            displayed,
        }
    }

    fn liability(threshold: &str, adjusted: &str, employee: &str) -> ResolvedIncome {
        ResolvedIncome::Liability {
            threshold_income: d(threshold),
            adjusted_income: d(adjusted),
            employee_pension: d(employee),
        }
    }

    fn comp(tax_year: &str, unused: Option<Decimal>) -> YearComputation {
        YearComputation {
            tax_year: tax_year.to_string(),
            allowance: None,
            tapered_allowance: None,
            taper: TaperInfo {
                applies: false,
                threshold_income: None,
                adjusted_income: None,
                income_source: PensionIncomeSource::None,
                reduction: Decimal::ZERO,
            },
            input: InputFigures {
                total: Decimal::ZERO,
                employee: None,
                employer: None,
                months: vec![],
            },
            unused,
            excluded: vec![],
            warnings: vec![],
        }
    }

    /// Case A: below both thresholds the full allowance stands.
    #[test]
    fn no_taper_when_both_thresholds_are_met() {
        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("150000", "180000", "0"),
            vec![inflow(2025, 5, 15, "24000", None)],
            true,
        ));
        assert!(!c.taper.applies);
        assert_eq!(c.taper.reduction, Decimal::ZERO);
        assert_eq!(c.tapered_allowance, Some(d("60000")));
        assert_eq!(c.input.total, d("24000"));
        assert_eq!(c.unused, Some(d("36000")));
    }

    /// Case B: both thresholds exceeded, the taper bites.
    #[test]
    fn taper_reduces_the_allowance() {
        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("210000", "300000", "0"),
            vec![inflow(2025, 6, 1, "24000", None)],
            true,
        ));
        assert!(c.taper.applies);
        assert_eq!(c.taper.threshold_income, Some(d("210000")));
        assert_eq!(c.taper.adjusted_income, Some(d("300000")));
        assert_eq!(c.taper.reduction, d("20000"));
        assert_eq!(c.tapered_allowance, Some(d("40000")));
        assert_eq!(c.unused, Some(d("16000")));
    }

    /// Case C: the reduction is floored at the year's minimum allowance.
    #[test]
    fn taper_floors_at_the_minimum_allowance() {
        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("210000", "400000", "0"),
            vec![],
            true,
        ));
        assert!(c.taper.applies);
        assert_eq!(c.taper.reduction, d("70000"));
        assert_eq!(c.tapered_allowance, Some(d("10000")));
        assert_eq!(c.unused, Some(d("10000")));
    }

    /// Case D: a sub-pound reduction floors to zero; the taper still applies.
    #[test]
    fn reduction_floors_to_whole_pounds() {
        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("210000", "260001", "0"),
            vec![],
            true,
        ));
        assert!(c.taper.applies);
        assert_eq!(c.taper.reduction, Decimal::ZERO);
        assert_eq!(c.tapered_allowance, Some(d("60000")));
    }

    /// Case E: carry-forward is the previous three years' unused allowance,
    /// oldest first, and the free-now total eats it after this year's own
    /// headroom.
    #[test]
    fn carry_forward_sums_the_previous_three_years() {
        let mut computations = BTreeMap::new();
        computations.insert("2022-23".to_string(), comp("2022-23", Some(d("10000"))));
        computations.insert("2023-24".to_string(), comp("2023-24", Some(d("0"))));
        computations.insert("2024-25".to_string(), comp("2024-25", Some(d("5000"))));
        let current = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("100000", "100000", "0"),
            vec![inflow(2025, 8, 1, "50000", None)],
            true,
        ));
        assert_eq!(current.unused, Some(d("10000")));

        let (sources, sum) = carry_forward(&computations, TaxYear::parse("2025-26").unwrap());
        assert_eq!(sum, d("15000"));
        assert_eq!(sources[0].tax_year, "2022-23");
        assert_eq!(sources[2].tax_year, "2024-25");

        let now = available_now(&current, sum);
        assert_eq!(now.carry_forward, d("15000"));
        assert_eq!(now.total, Some(d("25000")));
    }

    /// A prior year that over-contributed consumed the carry-forward of the
    /// years before it, so what is left for the target year is reduced: the
    /// excess is not allowance that is still free to give.
    #[test]
    fn a_prior_year_excess_consumes_earlier_carry_forward() {
        let mut computations = BTreeMap::new();
        computations.insert("2022-23".to_string(), comp("2022-23", Some(d("10000"))));

        // 2023-24 put in 70000 against a 60000 tapered allowance: a 10000
        // excess that eats 2022-23's unused and leaves nothing of its own.
        let mut excess_year = comp("2023-24", Some(Decimal::ZERO));
        excess_year.tapered_allowance = Some(d("60000"));
        excess_year.input.total = d("70000");
        computations.insert("2023-24".to_string(), excess_year);

        computations.insert("2024-25".to_string(), comp("2024-25", Some(d("5000"))));

        let (sources, sum) = carry_forward(&computations, TaxYear::parse("2025-26").unwrap());
        assert_eq!(sum, d("5000"));
        assert_eq!(sources[0].tax_year, "2022-23");
        assert_eq!(sources[0].unused, Some(Decimal::ZERO));
        assert_eq!(sources[1].tax_year, "2023-24");
        assert_eq!(sources[1].unused, Some(Decimal::ZERO));
        assert_eq!(sources[2].tax_year, "2024-25");
        assert_eq!(sources[2].unused, Some(d("5000")));
    }

    /// Case F: input past allowance plus carry-forward floors at zero and
    /// warns; the charge itself is not computed.
    #[test]
    fn over_contribution_floors_and_warns() {
        let current = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("100000", "100000", "0"),
            vec![inflow(2025, 8, 1, "80000", None)],
            true,
        ));
        assert_eq!(current.unused, Some(Decimal::ZERO));

        let now = available_now(&current, d("15000"));
        assert_eq!(now.this_year_unused, Some(Decimal::ZERO));
        assert_eq!(now.total, Some(Decimal::ZERO));

        let headroom = d("60000") + d("15000");
        let warning = over_contribution_warning("2025-26", current.input.total, headroom)
            .expect("over-contribution warns");
        assert!(warning.contains("2025-26"));
        assert!(warning.contains("exceeds"));
    }

    /// Case G: noted transfer-ins are excluded from input and listed.
    #[test]
    fn transfer_ins_are_excluded_and_listed() {
        let rows = vec![
            inflow(2025, 5, 1, "20000", None),
            inflow(2025, 6, 1, "36000", Some("TRANSFER-IN from an old scheme")),
        ];
        let (input, excluded) = split_transfers(&rows);
        let input_total: Decimal = input.iter().map(|r| r.amount).sum();
        assert_eq!(input_total, d("20000"));
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].amount, d("36000"));
        assert_eq!(excluded[0].date, "2025-06-01");
        assert_eq!(excluded[0].note, "TRANSFER-IN from an old scheme");

        // The match is case-insensitive and covers both spellings.
        assert!(is_transfer_in(Some("transfer in from work")));
        assert!(is_transfer_in(Some("Transfer-In (partial)")));
        assert!(!is_transfer_in(Some("contribution")));
        assert!(!is_transfer_in(None));
    }

    /// Case H: a year without pension rows renders nulls and a warning
    /// naming the missing keys, never an error and never a made-up number.
    #[test]
    fn missing_params_render_nulls_with_a_warning() {
        let missing = Err(vec!["pension_annual_allowance".to_string()]);
        let c = compute_year(facts(
            "2021-22",
            "2027-01-01",
            missing,
            ResolvedIncome::NotAssessed {
                reason: "no payslips".to_string(),
            },
            vec![inflow(2021, 5, 1, "5000", None)],
            true,
        ));
        assert_eq!(c.allowance, None);
        assert_eq!(c.tapered_allowance, None);
        assert_eq!(c.unused, None);
        assert_eq!(c.input.total, d("5000"));
        assert!(!c.taper.applies);
        assert_eq!(c.taper.income_source, PensionIncomeSource::None);
        assert_eq!(c.warnings.len(), 1, "the params warning says it once");
        let warning = &c.warnings[0];
        assert!(warning.contains("pension parameters"));
        assert!(warning.contains("2021-22"));
        assert!(warning.contains("pension_annual_allowance"));

        // A carry-forward source year (not displayed) stays quiet: its nulls
        // are the signal.
        let hidden = compute_year(facts(
            "2021-22",
            "2027-01-01",
            Err(vec!["pension_annual_allowance".to_string()]),
            ResolvedIncome::NotAssessed {
                reason: "no payslips".to_string(),
            },
            vec![],
            false,
        ));
        assert!(hidden.warnings.is_empty());
    }

    /// Case I, corrected per FA 2004 s228ZA(4)-(5) and the threshold fix:
    /// gift aid features in neither income figure, and threshold income is
    /// the liability's total income (net-pay taxable pay already excludes the
    /// employee contribution), so neither the plan's D4 sketch (adjusted
    /// 284000, threshold 228000) nor a "less employee pension" threshold
    /// (238000) holds.
    #[test]
    fn liability_income_excludes_gift_aid_from_both_figures() {
        let (threshold, adjusted) = liability_income(d("250000"), d("24000"));
        assert_eq!(threshold, d("250000"));
        assert_eq!(adjusted, d("274000"));

        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            ResolvedIncome::Liability {
                threshold_income: threshold,
                adjusted_income: adjusted,
                employee_pension: d("12000"),
            },
            vec![inflow(2025, 5, 1, "24000", None)],
            true,
        ));
        assert_eq!(c.taper.income_source, PensionIncomeSource::Liability);
        assert!(c.taper.applies);
        assert_eq!(c.taper.reduction, d("7000"));
        assert_eq!(c.tapered_allowance, Some(d("53000")));
        // The employee figure splits the input for display but is never
        // added to it.
        assert_eq!(c.input.total, d("24000"));
        assert_eq!(c.input.employee, Some(d("12000")));
        assert_eq!(c.input.employer, Some(d("12000")));
        assert_eq!(c.unused, Some(d("29000")));
    }

    /// Case J: the liability failed, the user's overrides carry the taper.
    /// The 2022-23 parameters are the seeded ones: the 240000 limit and the
    /// 4000 minimum, per GOV.UK.
    #[test]
    fn overrides_carry_the_taper_when_liability_fails() {
        let c = compute_year(facts(
            "2022-23",
            "2027-01-01",
            Ok(PensionParams {
                annual_allowance: d("40000"),
                taper_threshold_income: d("200000"),
                taper_threshold_adjusted: d("240000"),
                taper_rate: d("0.5"),
                taper_minimum_allowance: d("4000"),
                lump_sum_allowance: d("268275"),
            }),
            ResolvedIncome::User {
                threshold_income: d("205000"),
                adjusted_income: d("270000"),
            },
            vec![inflow(2022, 9, 1, "10000", None)],
            true,
        ));
        assert_eq!(c.taper.income_source, PensionIncomeSource::User);
        assert!(c.taper.applies);
        assert_eq!(c.taper.reduction, d("15000"));
        assert_eq!(c.tapered_allowance, Some(d("25000")));
        assert_eq!(c.input.employee, None);
        assert_eq!(c.unused, Some(d("15000")));
    }

    /// The current year zero-fills from its first month to today's, so
    /// export gaps show as gaps, and the gap warning names the zero months
    /// only when the year has any data at all.
    #[test]
    fn current_year_zero_fills_up_to_today() {
        let c = compute_year(facts(
            "2026-27",
            "2026-12-23",
            Ok(params()),
            liability("100000", "100000", "0"),
            vec![
                inflow(2026, 5, 1, "1000", None),
                inflow(2026, 7, 15, "2000", None),
            ],
            true,
        ));
        assert_eq!(c.input.total, d("3000"));
        let months = &c.input.months;
        assert_eq!(months.len(), 9, "April to December");
        assert_eq!(months[0].month, "2026-04");
        assert_eq!(months[0].amount, Decimal::ZERO);
        assert_eq!(months[1].month, "2026-05");
        assert_eq!(months[1].amount, d("1000"));
        assert_eq!(months[8].month, "2026-12");
        assert_eq!(months[8].amount, Decimal::ZERO);
        let warning = c
            .warnings
            .iter()
            .find(|w| w.contains("zero months"))
            .expect("gap warning");
        assert!(warning.contains("2026-04"));
        assert!(warning.contains("2026-12"));
    }

    /// A past year lists only the months with data, and rows outside the
    /// year's window never reach it.
    #[test]
    fn past_years_list_only_months_with_data() {
        let c = compute_year(facts(
            "2025-26",
            "2027-01-01",
            Ok(params()),
            liability("100000", "100000", "0"),
            vec![
                inflow(2024, 12, 1, "999", None),
                inflow(2025, 5, 1, "1000", None),
                inflow(2025, 9, 2, "2000", None),
            ],
            true,
        ));
        assert_eq!(c.input.months.len(), 2);
        assert_eq!(c.input.months[0].month, "2025-05");
        assert_eq!(c.input.months[1].month, "2025-09");
        assert_eq!(c.input.total, d("3000"));
        assert!(c.warnings.is_empty());
    }

    /// The report's year list runs current first, then the three previous,
    /// newest first, each with its own carry-forward breakdown oldest first.
    #[test]
    fn years_are_ordered_newest_first_with_carry_forward() {
        let mut computations = BTreeMap::new();
        for (label, unused) in [
            ("2020-21", None),
            ("2021-22", None),
            ("2022-23", Some(d("1000"))),
            ("2023-24", Some(d("2000"))),
            ("2024-25", Some(d("3000"))),
            ("2025-26", Some(d("4000"))),
            ("2026-27", Some(d("5000"))),
        ] {
            computations.insert(label.to_string(), comp(label, unused));
        }
        let years = assemble_years(&computations, TaxYear::parse("2026-27").unwrap());
        assert_eq!(years.len(), 4);
        assert_eq!(years[0].tax_year, "2026-27");
        assert_eq!(years[1].tax_year, "2025-26");
        assert_eq!(years[3].tax_year, "2023-24");

        // The current year's carry-forward draws on exactly the three
        // displayed previous years, oldest first.
        let cf: Vec<&str> = years[0]
            .carry_forward_from
            .iter()
            .map(|s| s.tax_year.as_str())
            .collect();
        assert_eq!(cf, vec!["2023-24", "2024-25", "2025-26"]);
        assert_eq!(years[0].carry_forward_available, d("9000"));

        // The oldest displayed year reaches into the unseeded window: nulls
        // that contribute nothing.
        assert_eq!(years[3].carry_forward_from[0].tax_year, "2020-21");
        assert_eq!(years[3].carry_forward_from[0].unused, None);
        assert_eq!(years[3].carry_forward_available, d("1000"));
    }
}
