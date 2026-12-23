//! RSU vest linking (plan 30): which `vest` investment events could a
//! payslip's vest line refer to, and which of them belong together.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;

use crate::income::line_types::IncomeLineType;
use crate::income::summary::vest_tolerance;
use crate::model::{
    IncomeBasis, IncomeRecord, IncomeSource, InvestmentEventType, VestCandidate, VestMatchStatus,
};
use crate::storage::db::Db;
use crate::util::fx::FxRateMap;

/// How long before the pay date a vest may fall: payroll books a quarter's
/// vests on one payslip about forty days after the last of them.
const WINDOW_BEFORE_DAYS: i64 = 60;

/// How long after the pay date a vest may fall.
const WINDOW_AFTER_DAYS: i64 = 7;

/// Most candidates the subset search looks at (2^16 subsets per line).
const MAX_SUBSET_CANDIDATES: usize = 16;

fn in_window(date: NaiveDate, anchor: NaiveDate) -> bool {
    date >= anchor - Duration::days(WINDOW_BEFORE_DAYS)
        && date <= anchor + Duration::days(WINDOW_AFTER_DAYS)
}

/// The indices of the subset of `values` whose sum is closest to `target`,
/// provided it lies within `vest_tolerance(target)`. Ties go to the fewest
/// values, then to the earliest (`values` are in date order). `None` when no
/// non-empty subset is close enough.
fn suggest_subset(values: &[Decimal], target: Decimal) -> Option<Vec<usize>> {
    let n = values.len().min(MAX_SUBSET_CANDIDATES);
    let tolerance = vest_tolerance(target);
    let mut best: Option<(Decimal, Vec<usize>)> = None;
    for mask in 1u32..(1u32 << n) {
        let picked: Vec<usize> = (0..n).filter(|i| mask & (1 << i) != 0).collect();
        let sum: Decimal = picked.iter().map(|&i| values[i]).sum();
        let gap = (sum - target).abs();
        if gap > tolerance {
            continue;
        }
        let better = match &best {
            None => true,
            Some((best_gap, best_picked)) => {
                (gap, picked.len(), &picked) < (*best_gap, best_picked.len(), best_picked)
            }
        };
        if better {
            best = Some((gap, picked));
        }
    }
    best.map(|(_, picked)| picked)
}

/// `vest` events of the source's profile from sixty days before to a week
/// after the record's pay date, plus any event already linked from one of the
/// record's lines, minus events linked from other records. The server suggests
/// which events belong to which `rsu_vest_value` line (`line_item_id`; largest
/// line first, the subset whose sum is closest to the line within tolerance).
/// Only suggested events carry a `line_item_id`, and `status` is `matched` when
/// the suggested events of that line sit within tolerance of its value. Empty
/// when the record has no `rsu_vest_value` line.
pub fn vest_candidates(
    db: &Db,
    source: &IncomeSource,
    record: &IncomeRecord,
    fx: &FxRateMap,
) -> Result<Vec<VestCandidate>> {
    let anchor = record
        .pay_date
        .as_deref()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .or_else(|| NaiveDate::parse_from_str(&record.period_end, "%Y-%m-%d").ok());
    let Some(anchor) = anchor else {
        return Ok(Vec::new());
    };
    let mut vest_lines: Vec<_> = record
        .line_items
        .iter()
        .filter(|l| l.line_type == IncomeLineType::RsuVestValue && l.basis == IncomeBasis::Period)
        .map(|l| (l, fx.convert_as_of_stored(l.amount, &l.currency, anchor)))
        .collect();
    if vest_lines.is_empty() {
        return Ok(Vec::new());
    }
    vest_lines.sort_by_key(|l| std::cmp::Reverse(l.1));

    let accounts = db.get_accounts(Some(&source.profile_id))?;
    let ids: Vec<String> = accounts.iter().map(|a| a.id.clone()).collect();
    let linked_elsewhere = db.vest_links_outside_record(&record.id)?;
    let linked_here: HashSet<&String> = vest_lines
        .iter()
        .flat_map(|(l, _)| l.investment_event_ids.iter())
        .collect();
    let mut events: Vec<_> = db
        .list_investment_events(None, None, Some("vest"), Some(&ids))?
        .into_iter()
        .filter(|ev| {
            ev.event_type == InvestmentEventType::Vest
                && in_window(ev.date.date(), anchor)
                && (linked_here.contains(&ev.id) || !linked_elsewhere.contains(&ev.id))
        })
        .collect();
    let mut present: HashSet<String> = events.iter().map(|e| e.id.clone()).collect();
    for (line, _) in &vest_lines {
        for id in &line.investment_event_ids {
            if present.contains(id) {
                continue;
            }
            if let Some(ev) = db.get_investment_event(id)? {
                present.insert(ev.id.clone());
                events.push(ev);
            }
        }
    }
    events.sort_by(|a, b| (a.date, &a.id).cmp(&(b.date, &b.id)));

    let values: Vec<Decimal> = events
        .iter()
        .map(|ev| {
            fx.convert_as_of_stored(
                ev.quantity * ev.price_per_share,
                &ev.currency,
                ev.date.date(),
            )
        })
        .collect();

    // The suggestion searches the latest candidates when there are more than
    // the cap. A line's pool leaves out events another line of the record
    // already holds, so a suggestion never puts one event on two lines.
    let skip = events.len().saturating_sub(MAX_SUBSET_CANDIDATES);
    let mut line_of: HashMap<usize, usize> = HashMap::new();
    let mut line_sums: HashMap<usize, Decimal> = HashMap::new();
    for (li, (_, line_value)) in vest_lines.iter().enumerate() {
        let pool: Vec<usize> = (skip..events.len())
            .filter(|i| !line_of.contains_key(i))
            .filter(|&i| {
                !vest_lines.iter().enumerate().any(|(other, (l, _))| {
                    other != li && l.investment_event_ids.contains(&events[i].id)
                })
            })
            .collect();
        let pool_values: Vec<Decimal> = pool.iter().map(|&i| values[i]).collect();
        if let Some(picked) = suggest_subset(&pool_values, *line_value) {
            for p in picked {
                line_of.insert(pool[p], li);
                *line_sums.entry(li).or_default() += pool_values[p];
            }
        }
    }

    let mut out = Vec::new();
    for (i, ev) in events.into_iter().enumerate() {
        let date = ev.date.date();
        let account_name = accounts
            .iter()
            .find(|a| a.id == ev.account_id)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let line = line_of.get(&i).copied();
        let status = match line {
            Some(li) => {
                let line_value = vest_lines[li].1;
                let sum = line_sums.get(&li).copied().unwrap_or_default();
                if (sum - line_value).abs() <= vest_tolerance(line_value) {
                    VestMatchStatus::Matched
                } else {
                    VestMatchStatus::Mismatch
                }
            }
            None => VestMatchStatus::Mismatch,
        };
        out.push(VestCandidate {
            investment_event_id: ev.id,
            account_name,
            symbol: ev.symbol,
            date: date.format("%Y-%m-%d").to_string(),
            quantity: ev.quantity,
            price_per_share: ev.price_per_share,
            currency: ev.currency,
            value_gbp: values[i],
            line_item_id: line.map(|li| vest_lines[li].0.id.clone()),
            status,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn n(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn window_runs_sixty_days_back_and_a_week_forward() {
        let anchor = d("2026-03-10");
        assert!(in_window(d("2026-01-09"), anchor));
        assert!(!in_window(d("2026-01-08"), anchor));
        assert!(in_window(d("2026-03-17"), anchor));
        assert!(!in_window(d("2026-03-18"), anchor));
    }

    #[test]
    fn subset_sums_to_the_line() {
        let values = [n("100"), n("250"), n("400"), n("75")];
        assert_eq!(suggest_subset(&values, n("650")), Some(vec![1, 2]));
        assert_eq!(suggest_subset(&values, n("175")), Some(vec![0, 3]));
    }

    #[test]
    fn subset_prefers_the_closest_then_fewest_then_earliest() {
        assert_eq!(
            suggest_subset(&[n("100"), n("100"), n("200")], n("200")),
            Some(vec![2])
        );
        assert_eq!(
            suggest_subset(&[n("100"), n("100"), n("100")], n("100")),
            Some(vec![0])
        );
        assert_eq!(
            suggest_subset(&[n("1000"), n("1002")], n("1001")),
            Some(vec![0])
        );
        assert_eq!(
            suggest_subset(&[n("1000"), n("1000.4")], n("1000.5")),
            Some(vec![1])
        );
    }

    #[test]
    fn subset_respects_the_relative_tolerance() {
        let big = [n("10000")];
        assert_eq!(suggest_subset(&big, n("10040")), Some(vec![0]));
        assert_eq!(suggest_subset(&big, n("10060")), None);
        let small = [n("100")];
        assert_eq!(suggest_subset(&small, n("100.9")), Some(vec![0]));
        assert_eq!(suggest_subset(&small, n("101.5")), None);
    }

    #[test]
    fn no_subset_when_nothing_fits() {
        assert_eq!(suggest_subset(&[], n("100")), None);
        assert_eq!(suggest_subset(&[n("5"), n("7")], n("100")), None);
    }
}
