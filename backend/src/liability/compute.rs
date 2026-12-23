//! The tax liability arithmetic (plan 32). Pure: no database, no FX, no HTTP.
//!
//! Income is stacked in the statutory order: non-savings first, then savings,
//! then dividends. Nil-rate slices (the savings starting rate, the personal
//! savings allowance and the dividend allowance) still use up band space, which
//! is why they are emitted as slices rather than subtracted.
//!
//! Rounding: each slice is `(amount * rate).round_dp(2)`, as in `crate::tax`.
//! HMRC rounds return entries to whole pounds, so a result can differ from an
//! SA302 by pennies to a few pounds.

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::liability::params::IncomeTaxParams;
use crate::liability::types::{
    BandLimits, CgtLiability, CgtStatus, Class4Nic, ComputationStep, GiftAidFigures, IncomeTotals,
    LiabilityItem, LiabilityOutcome, LiabilityTreatment, PaymentsOnAccount,
    PersonalAllowanceFigures, SliceBand, SliceIncomeType, StepKind, StudentLoanInfo, TaxLiability,
    TaxPaidLine, TaxSlice, TaxableFigures,
};
use crate::model::{TaxConfigEntry, TaxInputs};
use crate::tax::{DisposalForTax, compute_tax};

const ZERO: Decimal = Decimal::ZERO;
const EARLIER_YEARS_KEY: &str = "earlier_years_underpaid_in_code";

/// Income by character, in the preferred currency, plus the net Gift Aid gift.
#[derive(Debug, Clone, Copy)]
pub struct IncomeInputs {
    pub non_savings: Decimal,
    pub savings: Decimal,
    pub dividends: Decimal,
    pub gift_aid_net: Decimal,
}

/// Everything the income tax step works out.
#[derive(Debug, Clone)]
pub struct IncomeTaxResult {
    pub totals: IncomeTotals,
    pub gift_aid: GiftAidFigures,
    pub adjusted_net_income: Decimal,
    pub personal_allowance: PersonalAllowanceFigures,
    pub taxable: TaxableFigures,
    pub limits: BandLimits,
    pub slices: Vec<TaxSlice>,
    pub income_tax: Decimal,
    /// Unused (Gift Aid extended) basic rate band, the CGT headroom.
    pub cgt_headroom: Decimal,
    /// Which of savings and dividends took the leftover allowance, when it mattered.
    pub allowance_order_note: Option<String>,
}

struct Rates {
    basic: Decimal,
    higher: Decimal,
    additional: Decimal,
}

struct Stack<'a> {
    slices: &'a mut Vec<TaxSlice>,
    position: Decimal,
    basic_limit: Decimal,
    higher_limit: Decimal,
}

impl Stack<'_> {
    fn nil_band(
        &mut self,
        income_type: SliceIncomeType,
        band: SliceBand,
        amount: Decimal,
        rate: Decimal,
    ) {
        if amount > ZERO {
            self.slices.push(TaxSlice {
                income_type,
                band,
                amount,
                rate,
                tax: (amount * rate).round_dp(2),
            });
            self.position += amount;
        }
    }

    fn banded(&mut self, income_type: SliceIncomeType, amount: Decimal, rates: &Rates) {
        let mut left = amount;
        let bands = [
            (SliceBand::Basic, Some(self.basic_limit), rates.basic),
            (SliceBand::Higher, Some(self.higher_limit), rates.higher),
            (SliceBand::Additional, None, rates.additional),
        ];
        for (band, ceiling, rate) in bands {
            if left <= ZERO {
                break;
            }
            let room = ceiling.map_or(left, |c| (c - self.position).max(ZERO));
            let take = left.min(room);
            if take > ZERO {
                self.slices.push(TaxSlice {
                    income_type,
                    band,
                    amount: take,
                    rate,
                    tax: (take * rate).round_dp(2),
                });
                self.position += take;
                left -= take;
            }
        }
    }
}

struct StackedIncome {
    slices: Vec<TaxSlice>,
    income_tax: Decimal,
    non_savings_t: Decimal,
    savings_t: Decimal,
    dividends_t: Decimal,
}

/// Stack the income above the given allowance split and price each slice.
fn stack_income(
    p: &IncomeTaxParams,
    i: &IncomeInputs,
    against_non_savings: Decimal,
    (against_savings, against_dividends): (Decimal, Decimal),
    gross_gift: Decimal,
) -> StackedIncome {
    let non_savings_t = i.non_savings - against_non_savings;
    let savings_t = i.savings - against_savings;
    let dividends_t = i.dividends - against_dividends;
    let taxable_total = non_savings_t + savings_t + dividends_t;
    let basic_limit = p.basic_rate_limit + gross_gift;
    let higher_limit = p.higher_rate_limit + gross_gift;

    let mut slices = Vec::new();
    let mut stack = Stack {
        slices: &mut slices,
        position: ZERO,
        basic_limit,
        higher_limit,
    };

    stack.banded(
        SliceIncomeType::NonSavings,
        non_savings_t,
        &Rates {
            basic: p.basic_rate,
            higher: p.higher_rate,
            additional: p.additional_rate,
        },
    );

    let starting_room = (p.savings_starting_rate_limit - non_savings_t).max(ZERO);
    let starting = savings_t.min(starting_room);
    stack.nil_band(
        SliceIncomeType::Savings,
        SliceBand::Starting,
        starting,
        p.savings_starting_rate,
    );
    let psa = if taxable_total > higher_limit {
        p.psa_additional
    } else if taxable_total > basic_limit {
        p.psa_higher
    } else {
        p.psa_basic
    };
    let psa_used = (savings_t - starting).min(psa);
    stack.nil_band(
        SliceIncomeType::Savings,
        SliceBand::PersonalSavings,
        psa_used,
        ZERO,
    );
    stack.banded(
        SliceIncomeType::Savings,
        savings_t - starting - psa_used,
        &Rates {
            basic: p.savings_basic_rate,
            higher: p.savings_higher_rate,
            additional: p.savings_additional_rate,
        },
    );

    let allowance_used = dividends_t.min(p.dividend_allowance);
    stack.nil_band(
        SliceIncomeType::Dividends,
        SliceBand::DividendAllowance,
        allowance_used,
        ZERO,
    );
    stack.banded(
        SliceIncomeType::Dividends,
        dividends_t - allowance_used,
        &Rates {
            basic: p.dividend_ordinary_rate,
            higher: p.dividend_upper_rate,
            additional: p.dividend_additional_rate,
        },
    );

    let income_tax = slices.iter().map(|s| s.tax).sum();
    StackedIncome {
        slices,
        income_tax,
        non_savings_t,
        savings_t,
        dividends_t,
    }
}

/// Income tax for one year: Gift Aid, the tapered personal allowance, then the
/// non-savings, savings and dividend slices.
pub fn compute_income_tax(p: &IncomeTaxParams, i: &IncomeInputs) -> IncomeTaxResult {
    let total_income = i.non_savings + i.savings + i.dividends;

    let gross_gift = if i.gift_aid_net > ZERO && p.basic_rate < Decimal::ONE {
        (i.gift_aid_net / (Decimal::ONE - p.basic_rate)).round_dp(2)
    } else {
        i.gift_aid_net.max(ZERO)
    };
    let adjusted_net_income = (total_income - gross_gift).max(ZERO);
    let basic_limit = p.basic_rate_limit + gross_gift;
    let higher_limit = p.higher_rate_limit + gross_gift;

    let reduction = ((adjusted_net_income - p.pa_taper_threshold).max(ZERO) * p.pa_taper_rate)
        .floor()
        .min(p.personal_allowance);
    let available = p.personal_allowance - reduction;
    let against_non_savings = available.min(i.non_savings);
    let remaining = available - against_non_savings;
    let savings_first = (
        remaining.min(i.savings),
        (remaining - remaining.min(i.savings)).min(i.dividends),
    );
    let dividends_first = (
        (remaining - remaining.min(i.dividends)).min(i.savings),
        remaining.min(i.dividends),
    );
    let first = stack_income(p, i, against_non_savings, savings_first, gross_gift);
    let order_matters = savings_first != dividends_first;
    let second =
        order_matters.then(|| stack_income(p, i, against_non_savings, dividends_first, gross_gift));
    let dividends_better = second
        .as_ref()
        .is_some_and(|s| s.income_tax < first.income_tax);
    let ((against_savings, against_dividends), chosen) = match second {
        Some(second) if dividends_better => (dividends_first, second),
        _ => (savings_first, first),
    };
    let allowance_order_note = order_matters.then(|| {
        let (first_taker, second_taker) = if dividends_better {
            ("dividends", "savings")
        } else {
            ("savings", "dividends")
        };
        format!(
            "Left over after earnings, the allowance is set against {first_taker} before {second_taker} because that gives the lower tax."
        )
    });
    let StackedIncome {
        slices,
        income_tax,
        non_savings_t,
        savings_t,
        dividends_t,
    } = chosen;
    let taxable_total = non_savings_t + savings_t + dividends_t;

    IncomeTaxResult {
        totals: IncomeTotals {
            non_savings: i.non_savings,
            savings: i.savings,
            dividends: i.dividends,
            total_income,
        },
        gift_aid: GiftAidFigures {
            net_paid: i.gift_aid_net,
            gross: gross_gift,
            band_extension: gross_gift,
        },
        adjusted_net_income,
        personal_allowance: PersonalAllowanceFigures {
            standard: p.personal_allowance,
            reduction,
            available,
            against_non_savings,
            against_savings,
            against_dividends,
        },
        taxable: TaxableFigures {
            non_savings: non_savings_t,
            savings: savings_t,
            dividends: dividends_t,
            total: taxable_total,
        },
        limits: BandLimits {
            basic_rate_limit: basic_limit,
            higher_rate_limit: higher_limit,
        },
        slices,
        income_tax,
        cgt_headroom: (basic_limit - taxable_total).max(ZERO),
        allowance_order_note,
    }
}

/// Class 4 NIC on self-employment profit: the main rate between the lower and
/// upper profits limits, the additional rate above.
pub fn compute_class4(p: &IncomeTaxParams, profits: Decimal) -> Class4Nic {
    let main_amount =
        (profits.min(p.class4_upper_profits_limit) - p.class4_lower_profits_limit).max(ZERO);
    let additional_amount = (profits - p.class4_upper_profits_limit).max(ZERO);
    let total = (main_amount * p.class4_main_rate).round_dp(2)
        + (additional_amount * p.class4_additional_rate).round_dp(2);
    Class4Nic {
        profits,
        main_amount,
        main_rate: p.class4_main_rate,
        additional_amount,
        additional_rate: p.class4_additional_rate,
        total,
    }
}

/// What the database side hands to the computation.
#[derive(Debug, Clone)]
pub struct Gathered {
    pub tax_year: String,
    pub profile_id: String,
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub items: Vec<LiabilityItem>,
    /// `None` when the profile has no self-employment source.
    pub self_employment_profit: Option<Decimal>,
    pub paye: Vec<TaxPaidLine>,
    pub student_loan: Decimal,
    pub postgraduate_loan: Decimal,
    /// The year's disposals, or why the CGT engine could not produce them.
    pub cgt: Result<Vec<DisposalForTax>, String>,
    pub cgt_entries: Vec<TaxConfigEntry>,
    pub stored_inputs: TaxInputs,
    pub warnings: Vec<String>,
}

fn treated(items: &[LiabilityItem], t: LiabilityTreatment) -> Decimal {
    items
        .iter()
        .filter(|i| i.treatment == t)
        .map(|i| i.amount)
        .sum()
}

fn money(d: Decimal) -> String {
    let negative = d < ZERO;
    let text = format!("{:.2}", d.abs().round_dp(2));
    let (whole, frac) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (n, c) in whole.chars().enumerate() {
        if n > 0 && (whole.len() - n) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{}{grouped}.{frac}", if negative { "-" } else { "" })
}

fn percent(rate: Decimal) -> String {
    format!("{}%", (rate * Decimal::from(100)).normalize())
}

fn income_type_label(t: SliceIncomeType) -> &'static str {
    match t {
        SliceIncomeType::NonSavings => "Earnings and profits",
        SliceIncomeType::Savings => "Savings interest",
        SliceIncomeType::Dividends => "Dividends",
    }
}

fn band_label(b: SliceBand) -> &'static str {
    match b {
        SliceBand::Starting => "starting rate band",
        SliceBand::PersonalSavings => "personal savings allowance",
        SliceBand::DividendAllowance => "dividend allowance",
        SliceBand::Basic => "basic rate band",
        SliceBand::Higher => "higher rate band",
        SliceBand::Additional => "additional rate",
    }
}

fn step(
    key: &str,
    label: impl Into<String>,
    amount: Option<Decimal>,
    detail: Option<String>,
    kind: StepKind,
) -> ComputationStep {
    ComputationStep {
        key: key.to_string(),
        label: label.into(),
        amount,
        detail,
        kind,
    }
}

fn due_year(end_date: &str) -> Option<i32> {
    NaiveDate::parse_from_str(end_date, "%Y-%m-%d")
        .ok()
        .map(|d| d.year() + 1)
}

fn payments_on_account(
    p: &IncomeTaxParams,
    income_tax_and_class4: Decimal,
    paid_at_source: Decimal,
    end_date: &str,
) -> PaymentsOnAccount {
    let relevant = (income_tax_and_class4 - paid_at_source).max(ZERO);
    let share_at_source = if income_tax_and_class4 > ZERO {
        paid_at_source / income_tax_and_class4
    } else {
        Decimal::ONE
    };
    let over_threshold = relevant >= p.poa_threshold;
    let mostly_at_source = share_at_source > p.poa_deducted_at_source_fraction;
    let required = over_threshold && !mostly_at_source;
    let reason = if required {
        format!(
            "The part of the bill not taken at source ({}) is {} or more and no more than {} of the income tax and Class 4 was taken at source, so payments on account are normally due for the next year.",
            money(relevant),
            money(p.poa_threshold),
            percent(p.poa_deducted_at_source_fraction)
        )
    } else if !over_threshold {
        format!(
            "The part of the bill not taken at source ({}) is under {}.",
            money(relevant),
            money(p.poa_threshold)
        )
    } else {
        format!(
            "More than {} of the income tax and Class 4 was taken at source.",
            percent(p.poa_deducted_at_source_fraction)
        )
    };
    let due_dates = due_year(end_date)
        .map(|y| vec![format!("{y}-01-31"), format!("{y}-07-31")])
        .unwrap_or_default();
    PaymentsOnAccount {
        required,
        relevant_amount: relevant,
        each: if required {
            (relevant / Decimal::TWO).round_dp(2)
        } else {
            ZERO
        },
        due_dates,
        reason,
    }
}

/// Class 2 stopped being compulsory from 2024-25, so the wording depends on the year.
fn class2_warning(tax_year: &str) -> String {
    let start_year: u32 = tax_year
        .split('-')
        .next()
        .and_then(|y| y.parse().ok())
        .unwrap_or(u32::MAX);
    if start_year < 2024 {
        "Class 2 National Insurance (3.45 a week) is not included and was normally payable for this year if profits were 12,570 or more."
            .to_string()
    } else {
        "Class 2 National Insurance is not included. It is no longer compulsory for most self-employed people but may still apply to you."
            .to_string()
    }
}

/// Build the whole response from gathered figures and the year's parameters.
pub fn assemble(g: Gathered, p: &IncomeTaxParams) -> TaxLiability {
    let inputs = IncomeInputs {
        non_savings: treated(&g.items, LiabilityTreatment::NonSavings),
        savings: treated(&g.items, LiabilityTreatment::Savings),
        dividends: treated(&g.items, LiabilityTreatment::Dividends),
        gift_aid_net: treated(&g.items, LiabilityTreatment::Relief),
    };
    let it = compute_income_tax(p, &inputs);
    let class4 = g.self_employment_profit.map(|pr| compute_class4(p, pr));
    let class4_total = class4.as_ref().map_or(ZERO, |c| c.total);

    let mut warnings = g.warnings.clone();

    let stored_headroom = g.stored_inputs.allowable_income_remaining;
    let cgt = match &g.cgt {
        Err(reason) => {
            warnings.push(format!(
                "Capital gains tax could not be computed and is left out of the totals: {reason}"
            ));
            CgtLiability {
                status: CgtStatus::Unavailable,
                derived_headroom: it.cgt_headroom,
                stored_headroom,
                computation: None,
                reason: Some(reason.clone()),
                tax: ZERO,
            }
        }
        Ok(disposals) if disposals.is_empty() => CgtLiability {
            status: CgtStatus::None,
            derived_headroom: it.cgt_headroom,
            stored_headroom,
            computation: None,
            reason: None,
            tax: ZERO,
        },
        Ok(disposals) => {
            let mut cgt_inputs = g.stored_inputs.clone();
            cgt_inputs.allowable_income_remaining = it.cgt_headroom;
            match compute_tax(&g.tax_year, disposals, &g.cgt_entries, &cgt_inputs) {
                Ok(c) => CgtLiability {
                    status: CgtStatus::Computed,
                    derived_headroom: it.cgt_headroom,
                    stored_headroom,
                    tax: c.tax_due,
                    computation: Some(c),
                    reason: None,
                },
                Err(e) => {
                    warnings.push(format!(
                        "Capital gains tax could not be computed and is left out of the totals: {e}"
                    ));
                    CgtLiability {
                        status: CgtStatus::Unavailable,
                        derived_headroom: it.cgt_headroom,
                        stored_headroom,
                        computation: None,
                        reason: Some(e.to_string()),
                        tax: ZERO,
                    }
                }
            }
        }
    };

    let total_liability = it.income_tax + class4_total + cgt.tax;

    let mut tax_paid = g.paye.clone();
    let paye_total: Decimal = tax_paid.iter().map(|l| l.amount).sum();
    let at_source = g.stored_inputs.tax_deducted_at_source;
    let on_account = g.stored_inputs.payments_on_account_paid;
    let earlier_years = g.stored_inputs.earlier_years_underpaid_in_code;
    if earlier_years > ZERO {
        tax_paid.push(TaxPaidLine {
            key: EARLIER_YEARS_KEY.to_string(),
            label: "Less: PAYE collected for earlier years through the tax code".to_string(),
            amount: -earlier_years,
        });
    }
    if at_source > ZERO {
        tax_paid.push(TaxPaidLine {
            key: "tax_deducted_at_source".to_string(),
            label: "Tax deducted at source on other income".to_string(),
            amount: at_source,
        });
    }
    if on_account > ZERO {
        tax_paid.push(TaxPaidLine {
            key: "payments_on_account_paid".to_string(),
            label: "Payments on account already made".to_string(),
            amount: on_account,
        });
    }
    let paye_credited = paye_total - earlier_years;
    let total_paid = paye_credited + at_source + on_account;
    let balance = total_liability - total_paid;
    let outcome = match balance.cmp(&ZERO) {
        std::cmp::Ordering::Greater => LiabilityOutcome::Due,
        std::cmp::Ordering::Less => LiabilityOutcome::Refund,
        std::cmp::Ordering::Equal => LiabilityOutcome::Nil,
    };
    let balance_due_by = (outcome == LiabilityOutcome::Due)
        .then(|| due_year(&g.end_date).map(|y| format!("{y}-01-31")))
        .flatten();

    let poa = payments_on_account(
        p,
        it.income_tax + class4_total,
        paye_credited.max(ZERO) + at_source,
        &g.end_date,
    );

    if class4.is_some() {
        warnings.push(class2_warning(&g.tax_year));
    }
    if it.gift_aid.net_paid > ZERO
        && it.income_tax + cgt.tax < it.gift_aid.gross - it.gift_aid.net_paid
    {
        warnings.push(
            "Your income tax and capital gains tax are less than the basic rate tax relief claimed on your Gift Aid donations, so a Gift Aid charge may apply."
                .to_string(),
        );
    }
    if earlier_years > paye_total {
        warnings.push(
            "The earlier years amount is larger than the PAYE recorded for this year. Check it."
                .to_string(),
        );
    }
    let mut seen = std::collections::HashSet::new();
    warnings.retain(|w| seen.insert(w.clone()));

    let steps = build_steps(
        &g,
        p,
        &it,
        class4.as_ref(),
        &cgt,
        &tax_paid,
        total_liability,
        total_paid,
        balance,
        outcome,
    );

    TaxLiability {
        tax_year: g.tax_year,
        profile_id: g.profile_id,
        start_date: g.start_date,
        end_date: g.end_date,
        currency: g.currency,
        items: g.items,
        totals: it.totals,
        gift_aid: it.gift_aid,
        adjusted_net_income: it.adjusted_net_income,
        personal_allowance: it.personal_allowance,
        taxable: it.taxable,
        limits: it.limits,
        slices: it.slices,
        income_tax: it.income_tax,
        class4,
        cgt,
        total_liability,
        tax_paid,
        total_paid,
        balance,
        outcome,
        balance_due_by,
        payments_on_account: poa,
        student_loan: StudentLoanInfo {
            deducted_by_employer: g.student_loan,
            postgraduate_deducted_by_employer: g.postgraduate_loan,
            note: "Student loan deductions taken by employers are shown for information. They are not part of this bill, and any further repayment through self assessment is not calculated."
                .to_string(),
        },
        parameters: p.lines(),
        steps,
        warnings,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_steps(
    g: &Gathered,
    p: &IncomeTaxParams,
    it: &IncomeTaxResult,
    class4: Option<&Class4Nic>,
    cgt: &CgtLiability,
    tax_paid: &[TaxPaidLine],
    total_liability: Decimal,
    total_paid: Decimal,
    balance: Decimal,
    outcome: LiabilityOutcome,
) -> Vec<ComputationStep> {
    let mut steps = Vec::new();
    for item in g.items.iter().filter(|i| {
        matches!(
            i.treatment,
            LiabilityTreatment::NonSavings
                | LiabilityTreatment::Savings
                | LiabilityTreatment::Dividends
        )
    }) {
        steps.push(step(
            &format!("income:{}", item.key),
            item.label.clone(),
            Some(item.amount),
            item.note.clone(),
            StepKind::Income,
        ));
    }
    steps.push(step(
        "total_income",
        "Total income",
        Some(it.totals.total_income),
        None,
        StepKind::Subtotal,
    ));
    if it.gift_aid.net_paid > ZERO {
        steps.push(step(
            "gift_aid_gross",
            "Gift Aid donations, grossed up",
            Some(it.gift_aid.gross),
            Some(format!(
                "{} paid, divided by (1 - {}). Widens the basic and higher rate bands and reduces adjusted net income.",
                money(it.gift_aid.net_paid),
                percent(p.basic_rate)
            )),
            StepKind::Deduction,
        ));
    }
    steps.push(step(
        "adjusted_net_income",
        "Adjusted net income",
        Some(it.adjusted_net_income),
        None,
        StepKind::Subtotal,
    ));
    steps.push(step(
        "personal_allowance_standard",
        "Standard personal allowance",
        Some(it.personal_allowance.standard),
        None,
        StepKind::Info,
    ));
    if it.personal_allowance.reduction > ZERO {
        steps.push(step(
            "personal_allowance_reduction",
            "Personal allowance lost to the taper",
            Some(it.personal_allowance.reduction),
            Some(format!(
                "{} lost for each 1.00 of adjusted net income over {}",
                money(p.pa_taper_rate),
                money(p.pa_taper_threshold)
            )),
            StepKind::Deduction,
        ));
    }
    steps.push(step(
        "personal_allowance_available",
        "Personal allowance available",
        Some(it.personal_allowance.available),
        None,
        StepKind::Subtotal,
    ));
    if let Some(note) = &it.allowance_order_note {
        steps.push(step(
            "allowance_order",
            "Order the personal allowance is applied",
            None,
            Some(note.clone()),
            StepKind::Info,
        ));
    }
    steps.push(step(
        "taxable_income",
        "Taxable income after the personal allowance",
        Some(it.taxable.total),
        Some(format!(
            "Earnings and profits {}, savings {}, dividends {}",
            money(it.taxable.non_savings),
            money(it.taxable.savings),
            money(it.taxable.dividends)
        )),
        StepKind::Subtotal,
    ));
    for (n, s) in it.slices.iter().enumerate() {
        steps.push(step(
            &format!("slice:{n}"),
            format!(
                "{} in the {}",
                income_type_label(s.income_type),
                band_label(s.band)
            ),
            Some(s.tax),
            Some(format!("{} at {}", money(s.amount), percent(s.rate))),
            StepKind::Tax,
        ));
    }
    steps.push(step(
        "income_tax",
        "Income tax",
        Some(it.income_tax),
        None,
        StepKind::Subtotal,
    ));
    if let Some(c) = class4 {
        steps.push(step(
            "class4_main",
            "Class 4 National Insurance, main rate",
            Some((c.main_amount * c.main_rate).round_dp(2)),
            Some(format!(
                "{} at {}",
                money(c.main_amount),
                percent(c.main_rate)
            )),
            StepKind::Tax,
        ));
        if c.additional_amount > ZERO {
            steps.push(step(
                "class4_additional",
                "Class 4 National Insurance, above the upper limit",
                Some((c.additional_amount * c.additional_rate).round_dp(2)),
                Some(format!(
                    "{} at {}",
                    money(c.additional_amount),
                    percent(c.additional_rate)
                )),
                StepKind::Tax,
            ));
        }
        steps.push(step(
            "class4",
            "Class 4 National Insurance",
            Some(c.total),
            Some(format!("On profits of {}", money(c.profits))),
            StepKind::Subtotal,
        ));
    }
    match cgt.status {
        CgtStatus::Computed => steps.push(step(
            "cgt",
            "Capital gains tax",
            Some(cgt.tax),
            Some(format!(
                "Unused basic rate band used for the rates: {}",
                money(cgt.derived_headroom)
            )),
            StepKind::Tax,
        )),
        CgtStatus::Unavailable => steps.push(step(
            "cgt",
            "Capital gains tax",
            None,
            cgt.reason.clone(),
            StepKind::Info,
        )),
        CgtStatus::None => {}
    }
    steps.push(step(
        "total_liability",
        "Total tax and National Insurance due",
        Some(total_liability),
        None,
        StepKind::Total,
    ));
    for line in tax_paid {
        let earlier_years = line.key == EARLIER_YEARS_KEY;
        steps.push(step(
            &format!("paid:{}", line.key),
            line.label.clone(),
            Some(if earlier_years {
                line.amount.abs()
            } else {
                line.amount
            }),
            earlier_years.then(|| {
                "Taken off the PAYE above, so it is not credited against this year's bill"
                    .to_string()
            }),
            StepKind::Deduction,
        ));
    }
    steps.push(step(
        "total_paid",
        "Total already paid",
        Some(total_paid),
        None,
        StepKind::Subtotal,
    ));
    let (label, shown) = match outcome {
        LiabilityOutcome::Due => ("Balance to pay", balance),
        LiabilityOutcome::Refund => ("Refund due", balance.abs()),
        LiabilityOutcome::Nil => ("Nothing to pay", ZERO),
    };
    steps.push(step("balance", label, Some(shown), None, StepKind::Total));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    /// 2025-26 England, Wales and NI parameters, hand-entered.
    fn params_2025_26() -> IncomeTaxParams {
        IncomeTaxParams {
            personal_allowance: d("12570"),
            pa_taper_threshold: d("100000"),
            pa_taper_rate: d("0.5"),
            basic_rate_limit: d("37700"),
            higher_rate_limit: d("125140"),
            basic_rate: d("0.20"),
            higher_rate: d("0.40"),
            additional_rate: d("0.45"),
            savings_starting_rate_limit: d("5000"),
            savings_starting_rate: d("0"),
            savings_basic_rate: d("0.20"),
            savings_higher_rate: d("0.40"),
            savings_additional_rate: d("0.45"),
            psa_basic: d("1000"),
            psa_higher: d("500"),
            psa_additional: d("0"),
            dividend_allowance: d("500"),
            dividend_ordinary_rate: d("0.0875"),
            dividend_upper_rate: d("0.3375"),
            dividend_additional_rate: d("0.3935"),
            class4_lower_profits_limit: d("12570"),
            class4_upper_profits_limit: d("50270"),
            class4_main_rate: d("0.06"),
            class4_additional_rate: d("0.02"),
            poa_threshold: d("1000"),
            poa_deducted_at_source_fraction: d("0.80"),
        }
    }

    fn inputs(pay: &str, interest: &str, dividends: &str, gift_aid: &str) -> IncomeInputs {
        IncomeInputs {
            non_savings: d(pay),
            savings: d(interest),
            dividends: d(dividends),
            gift_aid_net: d(gift_aid),
        }
    }

    fn slice_tax(r: &IncomeTaxResult, t: SliceIncomeType, b: SliceBand) -> Decimal {
        r.slices
            .iter()
            .filter(|s| s.income_type == t && s.band == b)
            .map(|s| s.tax)
            .sum()
    }

    fn item(key: &str, amount: &str, treatment: LiabilityTreatment) -> LiabilityItem {
        LiabilityItem {
            key: key.to_string(),
            label: key.to_string(),
            source: crate::liability::types::LiabilitySource::Other,
            source_id: None,
            amount: d(amount),
            treatment,
            note: None,
        }
    }

    fn gathered(items: Vec<LiabilityItem>) -> Gathered {
        Gathered {
            tax_year: "2025-26".to_string(),
            profile_id: "alex".to_string(),
            start_date: "2025-04-06".to_string(),
            end_date: "2026-04-05".to_string(),
            currency: "GBP".to_string(),
            items,
            self_employment_profit: None,
            paye: vec![],
            student_loan: ZERO,
            postgraduate_loan: ZERO,
            cgt: Ok(vec![]),
            cgt_entries: vec![],
            stored_inputs: TaxInputs {
                profile_id: "alex".to_string(),
                tax_year: "2025-26".to_string(),
                brought_forward_losses: ZERO,
                allowable_income_remaining: ZERO,
                aea_claimed: true,
                tax_deducted_at_source: ZERO,
                payments_on_account_paid: ZERO,
                earlier_years_underpaid_in_code: ZERO,
                updated_at: None,
            },
            warnings: vec![],
        }
    }

    #[test]
    fn a_starting_rate_band_covers_the_savings() {
        let r = compute_income_tax(&params_2025_26(), &inputs("14000", "3000", "0", "0"));
        assert_eq!(r.taxable.non_savings, d("1430"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("286.00")
        );
        let starting = r
            .slices
            .iter()
            .find(|s| s.band == SliceBand::Starting)
            .expect("starting slice");
        assert_eq!(starting.amount, d("3000"));
        assert_eq!(r.income_tax, d("286.00"));
    }

    #[test]
    fn starting_rate_then_allowance_then_basic_rate() {
        let r = compute_income_tax(&params_2025_26(), &inputs("16000", "4000", "0", "0"));
        assert_eq!(r.taxable.non_savings, d("3430"));
        let amount = |b| {
            r.slices
                .iter()
                .find(|s| s.income_type == SliceIncomeType::Savings && s.band == b)
                .map(|s| s.amount)
        };
        assert_eq!(amount(SliceBand::Starting), Some(d("1570")));
        assert_eq!(amount(SliceBand::PersonalSavings), Some(d("1000")));
        assert_eq!(amount(SliceBand::Basic), Some(d("1430")));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Savings, SliceBand::Basic),
            d("286.00")
        );
        assert_eq!(r.income_tax, d("972.00"));
    }

    #[test]
    fn the_personal_allowance_spills_into_savings() {
        let r = compute_income_tax(&params_2025_26(), &inputs("10000", "8000", "0", "0"));
        assert_eq!(r.personal_allowance.against_non_savings, d("10000"));
        assert_eq!(r.personal_allowance.against_savings, d("2570"));
        assert_eq!(r.taxable.savings, d("5430"));
        let amount = |b| {
            r.slices
                .iter()
                .find(|s| s.band == b)
                .map(|s| s.amount)
                .unwrap_or_default()
        };
        assert_eq!(amount(SliceBand::Starting), d("5000"));
        assert_eq!(amount(SliceBand::PersonalSavings), d("430"));
        assert_eq!(r.income_tax, d("0.00"));
    }

    #[test]
    fn higher_rate_taxpayer_with_a_smaller_savings_allowance_and_dividends() {
        let r = compute_income_tax(&params_2025_26(), &inputs("60000", "800", "3000", "0"));
        assert_eq!(r.taxable.non_savings, d("47430"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("7540.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Higher),
            d("3892.00")
        );
        let psa = r
            .slices
            .iter()
            .find(|s| s.band == SliceBand::PersonalSavings)
            .expect("PSA slice");
        assert_eq!(psa.amount, d("500"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Savings, SliceBand::Higher),
            d("120.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Dividends, SliceBand::Higher),
            d("843.75")
        );
        assert_eq!(r.income_tax, d("12395.75"));
    }

    #[test]
    fn the_dividend_allowance_uses_band_space() {
        let r = compute_income_tax(&params_2025_26(), &inputs("42570", "0", "12000", "0"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("6000.00")
        );
        let basic = r
            .slices
            .iter()
            .find(|s| s.income_type == SliceIncomeType::Dividends && s.band == SliceBand::Basic)
            .expect("dividend basic slice");
        assert_eq!(basic.amount, d("7200"));
        assert_eq!(basic.tax, d("630.00"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Dividends, SliceBand::Higher),
            d("1451.25")
        );
        assert_eq!(r.income_tax, d("8081.25"));
    }

    #[test]
    fn above_the_taper_with_paye_the_balance_is_due() {
        let p = params_2025_26();
        let r = compute_income_tax(&p, &inputs("110000", "0", "0", "0"));
        assert_eq!(r.adjusted_net_income, d("110000"));
        assert_eq!(r.personal_allowance.reduction, d("5000"));
        assert_eq!(r.personal_allowance.available, d("7570"));
        assert_eq!(r.taxable.total, d("102430"));
        assert_eq!(r.income_tax, d("33432.00"));

        let mut g = gathered(vec![item("pay", "110000", LiabilityTreatment::NonSavings)]);
        g.paye = vec![TaxPaidLine {
            key: "paye:a".to_string(),
            label: "PAYE".to_string(),
            amount: d("32000"),
        }];
        let l = assemble(g, &p);
        assert_eq!(l.balance, d("1432.00"));
        assert_eq!(l.outcome, LiabilityOutcome::Due);
        assert_eq!(l.balance_due_by.as_deref(), Some("2027-01-31"));
        assert!(!l.payments_on_account.required, "95.7% was taken at source");
    }

    #[test]
    fn gift_aid_widens_the_bands_and_softens_the_taper() {
        let r = compute_income_tax(&params_2025_26(), &inputs("110000", "0", "0", "4000"));
        assert_eq!(r.gift_aid.gross, d("5000.00"));
        assert_eq!(r.adjusted_net_income, d("105000.00"));
        assert_eq!(r.personal_allowance.available, d("10070"));
        assert_eq!(r.taxable.total, d("99930"));
        assert_eq!(r.limits.basic_rate_limit, d("42700.00"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("8540.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Higher),
            d("22892.00")
        );
        assert_eq!(r.income_tax, d("31432.00"));
    }

    #[test]
    fn gift_aid_feeds_the_cgt_headroom() {
        let p = params_2025_26();
        let r = compute_income_tax(&p, &inputs("45000", "0", "0", "800"));
        assert_eq!(r.taxable.total, d("32430"));
        assert_eq!(r.income_tax, d("6486.00"));
        assert_eq!(r.cgt_headroom, d("6270.00"));
        let without = compute_income_tax(&p, &inputs("45000", "0", "0", "0"));
        assert_eq!(without.cgt_headroom, d("5270"));

        let cgt_entry = |kind: &str, rate: &str| TaxConfigEntry {
            tax_year: "2025-26".to_string(),
            kind: "rate".to_string(),
            rate_kind: kind.to_string(),
            valid_from: "2025-04-06".to_string(),
            valid_to: "2026-04-05".to_string(),
            amount: None,
            rate: Some(d(rate)),
            updated_at: None,
        };
        let mut g = gathered(vec![
            item("pay", "45000", LiabilityTreatment::NonSavings),
            item("gift_aid", "800", LiabilityTreatment::Relief),
        ]);
        g.cgt = Ok(vec![DisposalForTax {
            disposal_date: NaiveDate::from_ymd_opt(2025, 9, 1).unwrap(),
            gain_loss: d("10000"),
        }]);
        g.cgt_entries = vec![
            cgt_entry("basic", "0.18"),
            cgt_entry("higher", "0.24"),
            TaxConfigEntry {
                kind: "aea".to_string(),
                rate_kind: String::new(),
                amount: Some(d("3000")),
                rate: None,
                ..cgt_entry("basic", "0")
            },
        ];
        let l = assemble(g, &p);
        assert_eq!(l.cgt.status, CgtStatus::Computed);
        assert_eq!(l.cgt.derived_headroom, d("6270.00"));
        assert_eq!(l.cgt.stored_headroom, ZERO);
        assert_eq!(l.cgt.tax, d("1303.80"));
        assert_eq!(l.total_liability, d("7789.80"));
    }

    #[test]
    fn additional_rate_taxpayer_with_extended_limits_and_no_savings_allowance() {
        let r = compute_income_tax(&params_2025_26(), &inputs("150000", "2000", "0", "8000"));
        assert_eq!(r.gift_aid.gross, d("10000.00"));
        assert_eq!(r.adjusted_net_income, d("142000.00"));
        assert_eq!(r.personal_allowance.available, ZERO);
        assert_eq!(r.limits.basic_rate_limit, d("47700.00"));
        assert_eq!(r.limits.higher_rate_limit, d("135140.00"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("9540.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Higher),
            d("34976.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Additional),
            d("6687.00")
        );
        assert!(
            r.slices
                .iter()
                .all(|s| s.band != SliceBand::PersonalSavings)
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Savings, SliceBand::Additional),
            d("900.00")
        );
        assert_eq!(r.income_tax, d("52103.00"));
    }

    #[test]
    fn self_employed_pays_class_4_and_needs_payments_on_account() {
        let p = params_2025_26();
        let mut g = gathered(vec![item(
            "profit",
            "30000",
            LiabilityTreatment::NonSavings,
        )]);
        g.self_employment_profit = Some(d("30000"));
        let l = assemble(g, &p);
        assert_eq!(l.income_tax, d("3486.00"));
        let c4 = l.class4.as_ref().expect("class 4");
        assert_eq!(c4.main_amount, d("17430"));
        assert_eq!(c4.total, d("1045.80"));
        assert_eq!(l.total_liability, d("4531.80"));
        assert_eq!(l.balance, d("4531.80"));
        assert!(l.payments_on_account.required);
        assert_eq!(l.payments_on_account.each, d("2265.90"));
        assert_eq!(
            l.payments_on_account.due_dates,
            vec!["2027-01-31", "2027-07-31"]
        );
        assert!(l.warnings.iter().any(|w| w.contains("Class 2")));
    }

    #[test]
    fn class_4_above_the_upper_limit_uses_the_additional_rate() {
        let c = compute_class4(&params_2025_26(), d("60270"));
        assert_eq!(c.main_amount, d("37700"));
        assert_eq!(c.additional_amount, d("10000"));
        assert_eq!(c.total, d("2462.00"));
    }

    #[test]
    fn the_2023_24_parameters_give_a_bigger_dividend_allowance() {
        let mut p = params_2025_26();
        p.dividend_allowance = d("1000");
        p.class4_main_rate = d("0.09");
        let r = compute_income_tax(&p, &inputs("20000", "0", "1500", "0"));
        assert_eq!(r.taxable.non_savings, d("7430"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("1486.00")
        );
        let allowance = r
            .slices
            .iter()
            .find(|s| s.band == SliceBand::DividendAllowance)
            .expect("allowance slice");
        assert_eq!(allowance.amount, d("1000"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Dividends, SliceBand::Basic),
            d("43.75")
        );
        assert_eq!(r.income_tax, d("1529.75"));
    }

    #[test]
    fn the_taper_rounds_down_to_whole_pounds() {
        let r = compute_income_tax(&params_2025_26(), &inputs("100003", "0", "0", "0"));
        assert_eq!(r.personal_allowance.reduction, d("1"));
        assert_eq!(r.personal_allowance.available, d("12569"));
    }

    #[test]
    fn tax_paid_above_the_bill_is_a_refund() {
        let p = params_2025_26();
        let mut g = gathered(vec![
            item("pay", "14000", LiabilityTreatment::NonSavings),
            item("interest", "3000", LiabilityTreatment::Savings),
        ]);
        g.paye = vec![TaxPaidLine {
            key: "paye:a".to_string(),
            label: "PAYE".to_string(),
            amount: d("300.00"),
        }];
        let l = assemble(g, &p);
        assert_eq!(l.income_tax, d("286.00"));
        assert_eq!(l.balance, d("-14.00"));
        assert_eq!(l.outcome, LiabilityOutcome::Refund);
        assert_eq!(l.balance_due_by, None);
        assert_eq!(
            l.steps.last().map(|s| (s.key.as_str(), s.amount)),
            Some(("balance", Some(d("14.00"))))
        );
    }

    fn paye_line(amount: &str) -> TaxPaidLine {
        TaxPaidLine {
            key: "paye:a".to_string(),
            label: "PAYE".to_string(),
            amount: d(amount),
        }
    }

    #[test]
    fn a_plain_employment_liability_has_no_warnings() {
        let mut g = gathered(vec![item("pay", "30000", LiabilityTreatment::NonSavings)]);
        g.paye = vec![paye_line("3000")];
        let l = assemble(g, &params_2025_26());
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    }

    #[test]
    fn earlier_years_in_the_tax_code_are_taken_off_the_paye_credited() {
        let p = params_2025_26();
        let build = |earlier_years: &str| {
            let mut g = gathered(vec![
                item("pay", "14000", LiabilityTreatment::NonSavings),
                item("interest", "3000", LiabilityTreatment::Savings),
            ]);
            g.paye = vec![paye_line("300.00")];
            g.stored_inputs.earlier_years_underpaid_in_code = d(earlier_years);
            assemble(g, &p)
        };
        let without = build("0");
        let with = build("100.00");

        assert_eq!(without.tax_paid.len(), 1);
        assert_eq!(with.tax_paid.len(), 2);
        let line = &with.tax_paid[1];
        assert_eq!(line.key, "earlier_years_underpaid_in_code");
        assert_eq!(
            line.label,
            "Less: PAYE collected for earlier years through the tax code"
        );
        assert_eq!(line.amount, d("-100.00"));
        assert_eq!(
            with.tax_paid.iter().map(|l| l.amount).sum::<Decimal>(),
            with.total_paid
        );
        assert_eq!(with.total_paid, d("200.00"));
        assert_eq!(with.balance, without.balance + d("100.00"));
        assert_eq!(with.balance, d("86.00"));
        assert_eq!(with.outcome, LiabilityOutcome::Due);
        assert_eq!(with.balance_due_by.as_deref(), Some("2027-01-31"));
        assert_eq!(without.outcome, LiabilityOutcome::Refund);
        assert!(with.warnings.is_empty(), "{:?}", with.warnings);

        let step = with
            .steps
            .iter()
            .find(|s| s.key == "paid:earlier_years_underpaid_in_code")
            .expect("its own step");
        assert_eq!(step.label, line.label);
        assert_eq!(step.amount, Some(d("100.00")));
        assert_eq!(step.kind, StepKind::Deduction);
        assert!(step.detail.is_some());
        assert!(
            without
                .steps
                .iter()
                .all(|s| s.key != "paid:earlier_years_underpaid_in_code")
        );
    }

    #[test]
    fn payments_on_account_use_the_paye_left_after_earlier_years() {
        let p = params_2025_26();
        let build = |earlier_years: &str| {
            let mut g = gathered(vec![item("pay", "110000", LiabilityTreatment::NonSavings)]);
            g.paye = vec![paye_line("32000")];
            g.stored_inputs.earlier_years_underpaid_in_code = d(earlier_years);
            assemble(g, &p)
        };
        let without = build("0");
        assert!(!without.payments_on_account.required, "95.7% at source");

        let with = build("8000");
        assert_eq!(with.balance, d("9432.00"));
        assert!(with.payments_on_account.required, "71.8% at source");
        assert_eq!(with.payments_on_account.relevant_amount, d("9432.00"));
        assert_eq!(with.payments_on_account.each, d("4716.00"));
    }

    #[test]
    fn a_negative_employer_paye_line_keeps_its_sign_and_gets_no_detail() {
        let mut g = gathered(vec![item("pay", "20000", LiabilityTreatment::NonSavings)]);
        g.paye = vec![paye_line("-50")];
        let l = assemble(g, &params_2025_26());
        let step = l
            .steps
            .iter()
            .find(|s| s.key == "paid:paye:a")
            .expect("the PAYE step");
        assert_eq!(step.amount, Some(d("-50")));
        assert!(step.detail.is_none());
        assert_eq!(l.total_paid, d("-50"));
    }

    #[test]
    fn earlier_years_larger_than_the_paye_is_flagged_not_capped() {
        let mut g = gathered(vec![item("pay", "20000", LiabilityTreatment::NonSavings)]);
        g.paye = vec![paye_line("500")];
        g.stored_inputs.earlier_years_underpaid_in_code = d("800");
        let l = assemble(g, &params_2025_26());
        assert_eq!(l.total_paid, d("-300"));
        assert!(
            l.warnings
                .iter()
                .any(|w| w.contains("earlier years amount is larger"))
        );
    }

    #[test]
    fn a_cgt_failure_leaves_cgt_out_with_a_warning() {
        let mut g = gathered(vec![item("pay", "20000", LiabilityTreatment::NonSavings)]);
        g.cgt = Err("a rate is missing".to_string());
        let l = assemble(g, &params_2025_26());
        assert_eq!(l.cgt.status, CgtStatus::Unavailable);
        assert_eq!(l.cgt.tax, ZERO);
        assert_eq!(l.total_liability, l.income_tax);
        assert!(l.warnings.iter().any(|w| w.contains("a rate is missing")));
    }

    #[test]
    fn a_gift_aid_charge_is_flagged_when_tax_is_below_the_relief() {
        let g = gathered(vec![
            item("pay", "13000", LiabilityTreatment::NonSavings),
            item("gift_aid", "800", LiabilityTreatment::Relief),
        ]);
        let l = assemble(g, &params_2025_26());
        assert!(l.warnings.iter().any(|w| w.contains("Gift Aid charge")));
    }

    #[test]
    fn leftover_allowance_goes_to_dividends_when_that_is_cheaper() {
        let r = compute_income_tax(&params_2025_26(), &inputs("0", "5000", "20000", "0"));
        assert_eq!(r.personal_allowance.against_savings, ZERO);
        assert_eq!(r.personal_allowance.against_dividends, d("12570"));
        assert_eq!(r.taxable.dividends, d("7430"));
        assert_eq!(r.income_tax, d("606.38"));
        assert!(
            r.allowance_order_note
                .is_some_and(|n| n.contains("dividends before savings"))
        );
    }

    #[test]
    fn leftover_allowance_stays_on_savings_when_that_is_as_cheap() {
        let r = compute_income_tax(&params_2025_26(), &inputs("10000", "8000", "0", "0"));
        assert_eq!(r.personal_allowance.against_savings, d("2570"));
        assert_eq!(r.allowance_order_note, None);
    }

    #[test]
    fn the_allowance_order_is_a_computation_step() {
        let g = gathered(vec![
            item("savings", "5000", LiabilityTreatment::Savings),
            item("dividends", "20000", LiabilityTreatment::Dividends),
        ]);
        let l = assemble(g, &params_2025_26());
        assert!(l.steps.iter().any(|s| s.key == "allowance_order"));
        assert_eq!(l.income_tax, d("606.38"));
    }

    #[test]
    fn the_savings_allowance_stays_basic_at_exactly_the_basic_rate_limit() {
        let at_limit = compute_income_tax(&params_2025_26(), &inputs("49270", "1000", "0", "0"));
        let psa = |r: &IncomeTaxResult| {
            r.slices
                .iter()
                .find(|s| s.band == SliceBand::PersonalSavings)
                .map(|s| s.amount)
        };
        assert_eq!(at_limit.taxable.total, d("37700"));
        assert_eq!(psa(&at_limit), Some(d("1000")));
        let over = compute_income_tax(&params_2025_26(), &inputs("49270", "1001", "0", "0"));
        assert_eq!(psa(&over), Some(d("500")));
    }

    #[test]
    fn the_starting_rate_band_and_dividends_combine() {
        let r = compute_income_tax(&params_2025_26(), &inputs("15000", "4000", "2000", "0"));
        assert_eq!(
            slice_tax(&r, SliceIncomeType::NonSavings, SliceBand::Basic),
            d("486.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Savings, SliceBand::Basic),
            d("86.00")
        );
        assert_eq!(
            slice_tax(&r, SliceIncomeType::Dividends, SliceBand::Basic),
            d("131.25")
        );
        assert_eq!(r.income_tax, d("703.25"));
    }

    #[test]
    fn payments_on_account_are_required_at_exactly_the_threshold() {
        let p = params_2025_26();
        let at = payments_on_account(&p, d("1000"), ZERO, "2026-04-05");
        assert!(at.required);
        let under = payments_on_account(&p, d("999.99"), ZERO, "2026-04-05");
        assert!(!under.required);
        assert!(under.reason.contains("under 1,000.00"));
    }

    #[test]
    fn payments_on_account_are_required_when_exactly_80_percent_was_taken_at_source() {
        let p = params_2025_26();
        let exactly = payments_on_account(&p, d("10000"), d("8000"), "2026-04-05");
        assert!(exactly.required);
        let more = payments_on_account(&p, d("10000"), d("8001"), "2026-04-05");
        assert!(!more.required);
        assert!(more.reason.starts_with("More than 80%"));
    }

    #[test]
    fn the_class_2_warning_depends_on_the_year() {
        assert!(class2_warning("2023-24").contains("3.45 a week"));
        assert!(class2_warning("2024-25").contains("no longer compulsory"));
        assert!(class2_warning("2025-26").contains("no longer compulsory"));
    }

    #[test]
    fn money_is_grouped_and_signed() {
        assert_eq!(money(d("1234567.5")), "1,234,567.50");
        assert_eq!(money(d("-14")), "-14.00");
        assert_eq!(percent(d("0.0875")), "8.75%");
    }
}
