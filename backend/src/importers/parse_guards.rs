//! Deterministic checks on what the parsing model returned.
//!
//! The model reads the documents; these checks catch the faults it makes
//! often enough to matter and that can be decided from data the server holds:
//! the account's own history, the household's names, the last stored holdings
//! and the transactions of the same upload.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use once_cell::sync::Lazy;
use regex::Regex;
use rust_decimal::Decimal;

use super::investments_parser::ParsedInvestmentRow;
use super::unified::UnifiedStatementRow;
use crate::importers::unified_parser::HoldingSummary;
use crate::model::{CategoryNode, CategoryType, Holding, HoldingType};
use crate::storage::Db;
use crate::util::normalize_description;

/// Only history inside this window counts: a payee that moved category last
/// quarter follows the new category, not the old majority.
pub const PAYEE_HISTORY_DAYS: i64 = 180;

const MIN_PAYEE_HISTORY: u32 = 2;
const HISTORY_OVERRIDE_CONFIDENCE: f32 = 0.9;
const REMARKS_DESCRIPTION_CHARS: usize = 80;

/// A ratio to the last stored price inside [`PENCE_RATIO_LOW`]..=[`PENCE_RATIO_HIGH`]
/// is a pence-for-pounds slip; one at or beyond `SUSPECT_RATIO` from 1 in
/// either direction is reported without being changed.
const PENCE_RATIO_LOW: i64 = 80;
const PENCE_RATIO_HIGH: i64 = 125;
const SUSPECT_RATIO: i64 = 20;

/// How the same payee at the same amount was categorised on this account
/// inside [`PAYEE_HISTORY_DAYS`].
#[derive(Debug, Clone)]
pub struct PayeeHistoryRow {
    /// `normalize_description` form of the stored description.
    pub payee: String,
    pub amount: Decimal,
    pub category_id: String,
    pub count: u32,
}

/// Everything the transaction checks need beyond the rows themselves.
#[derive(Debug, Clone, Default)]
pub struct GuardContext {
    /// Institution of the account being parsed.
    pub institution: String,
    /// Names of household members who do not hold this account.
    pub other_member_names: Vec<String>,
    /// The leaf category for moving money between the household's own accounts.
    pub transfer_category_id: Option<String>,
    pub payee_history: Vec<PayeeHistoryRow>,
}

/// Load what the transaction checks need for one account.
pub fn build_guard_context(
    db: &Db,
    account_id: &str,
    institution: &str,
    household: &Household,
    categories: &[CategoryNode],
) -> GuardContext {
    let since = chrono::Local::now().date_naive() - Duration::days(PAYEE_HISTORY_DAYS);
    let payee_history = db
        .account_payee_history(account_id, since)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "parse: payee history unavailable, skipping the history check");
            Vec::new()
        });
    GuardContext {
        institution: institution.to_string(),
        other_member_names: household.other_member_names.clone(),
        transfer_category_id: transfer_category_id(categories),
        payee_history,
    }
}

/// The leaf category for moving money between one's own accounts: the one
/// named "Transfers" if several are typed that way, else the only one.
pub fn transfer_category_id(nodes: &[CategoryNode]) -> Option<String> {
    fn leaves<'a>(nodes: &'a [CategoryNode], out: &mut Vec<&'a CategoryNode>) {
        for node in nodes {
            if node.children.is_empty() {
                if node.category_type == CategoryType::InternalTransfer {
                    out.push(node);
                }
            } else {
                leaves(&node.children, out);
            }
        }
    }
    let mut candidates = Vec::new();
    leaves(nodes, &mut candidates);
    match candidates.as_slice() {
        [only] => Some(only.id.clone()),
        many => many
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case("transfers"))
            .map(|c| c.id.clone()),
    }
}

// ── Household ───────────────────────────────────────────────────────────────

/// The names that identify who holds an account and who else is in the household.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Household {
    pub holder_names: Vec<String>,
    pub other_member_names: Vec<String>,
}

/// Split profiles into the holders of an account and everyone else.
///
/// `aliases` is the `FYNANCE_PROFILE_ALIASES` value, `id:name|name;id:name`,
/// naming the ways a person's name is printed on statements: a profile with a
/// short display name appears on a bank PDF under a fuller legal name. Profile
/// ids absent from `profiles` are ignored.
pub fn resolve_household(
    profiles: &[(String, String)],
    holder_ids: &[String],
    aliases: Option<&str>,
) -> Household {
    let mut alias_map: HashMap<String, Vec<String>> = HashMap::new();
    for group in aliases.unwrap_or_default().split(';') {
        let Some((id, names)) = group.split_once(':') else {
            continue;
        };
        for name in names.split('|').map(str::trim).filter(|n| !n.is_empty()) {
            alias_map
                .entry(id.trim().to_string())
                .or_default()
                .push(name.to_string());
        }
    }

    let mut household = Household::default();
    for (id, name) in profiles {
        // A bare single-word display name ("Ada") is matched loosely and drags
        // merchants into Transfers. A fuller alias spells out what the bank
        // prints, so register the bare name only when no fuller one exists or
        // the display name is itself multi-part.
        let aliases = alias_map.get(id).cloned().unwrap_or_default();
        let mut names = Vec::new();
        if aliases.is_empty() || words(name).len() > 1 {
            names.push(name.clone());
        }
        names.extend(aliases);
        if holder_ids.contains(id) {
            household.holder_names.extend(names);
        } else {
            household.other_member_names.extend(names);
        }
    }
    household
}

/// Lower-case alphanumeric words of `text`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether every part of `name` appears in `haystack`. A part must equal a
/// word, or, once another part of the same name has matched a whole word, sit
/// at the front of a longer one ("iwebach" inside "iwebacha"): bank wording
/// runs names together, but a part must not fire anywhere inside an unrelated
/// word ("peter" inside "peterborough", "smith" inside "whsmith"). Parts
/// shorter than five letters match whole words only, so a display name like
/// "ada" never fires on "adagio". A fuller alias covers statement wording by
/// carrying the bank's own tokens.
fn mentions_name(haystack: &[String], name: &str) -> bool {
    let parts = words(name);
    if parts.is_empty() {
        return false;
    }
    let whole_word = |part: &str| haystack.iter().any(|w| w == part);
    // Some part matching a whole word anchors the name. Prefix matching for
    // the other parts is only safe with that anchor, and a single-part name
    // never has one.
    let anchored = parts.iter().any(|part| whole_word(part));
    parts.iter().all(|part| {
        whole_word(part)
            || (part.len() >= 5
                && anchored
                && haystack.iter().any(|w| w.starts_with(part.as_str())))
    })
}

// ── Transactions ────────────────────────────────────────────────────────────

/// Counts of what [`apply_transaction_guards`] changed, for the parse notes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TransactionGuardReport {
    pub descriptions_from_remarks: usize,
    pub bolt_rows: usize,
    pub categories_from_history: usize,
    pub household_transfers: usize,
}

impl TransactionGuardReport {
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.descriptions_from_remarks > 0 {
            notes.push(format!(
                "{} rows named only after the bank were renamed from their remarks text",
                self.descriptions_from_remarks
            ));
        }
        if self.bolt_rows > 0 {
            notes.push(format!(
                "{} rows with a garbled Bolt merchant string were renamed Bolt",
                self.bolt_rows
            ));
        }
        if self.categories_from_history > 0 {
            notes.push(format!(
                "{} rows recategorised to match this account's recent history for the same payee and amount",
                self.categories_from_history
            ));
        }
        if self.household_transfers > 0 {
            notes.push(format!(
                "{} rows naming another household member were set to the transfer category",
                self.household_transfers
            ));
        }
        notes
    }
}

static BOLT_MERCHANT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)3PG\d+\s*B\s*(?:LT|O\s*T)\b").unwrap());

/// Fix the faults the model makes on transaction rows, in place.
pub fn apply_transaction_guards(
    rows: &mut [UnifiedStatementRow],
    ctx: &GuardContext,
) -> TransactionGuardReport {
    let mut report = TransactionGuardReport::default();
    for row in rows.iter_mut() {
        if name_from_remarks(row, &ctx.institution) {
            report.descriptions_from_remarks += 1;
        }
        if name_bolt(row) {
            report.bolt_rows += 1;
        }
        if category_from_history(row, &ctx.payee_history) {
            report.categories_from_history += 1;
        }
        if household_transfer(row, ctx) {
            report.household_transfers += 1;
        }
    }
    report
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_institution_name(text: &str, institution: &str) -> bool {
    let (text, institution) = (squash(text), squash(institution));
    !text.is_empty()
        && !institution.is_empty()
        && (text == institution || (text.len() >= 4 && institution.contains(&text)))
}

/// A row whose description (or merchant) is just the bank's own name has lost
/// the wording that says what it is; the remarks column keeps it in `notes`.
fn name_from_remarks(row: &mut UnifiedStatementRow, institution: &str) -> bool {
    let merchant_is_bank = row
        .merchant
        .as_deref()
        .is_some_and(|m| is_institution_name(m, institution));
    if !merchant_is_bank && !is_institution_name(&row.description, institution) {
        return false;
    }
    let Some(remarks) = row.notes.as_deref().map(short_remarks) else {
        return false;
    };
    if remarks.is_empty() {
        return false;
    }
    row.description = remarks;
    if merchant_is_bank {
        row.merchant = None;
    }
    true
}

/// The remarks collapsed to one line and cut at a word boundary.
fn short_remarks(notes: &str) -> String {
    let collapsed = notes.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= REMARKS_DESCRIPTION_CHARS {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(REMARKS_DESCRIPTION_CHARS).collect();
    match cut.rfind(' ') {
        Some(i) if i > 0 => cut[..i].to_string(),
        _ => cut,
    }
}

/// GT Bank PDFs lose letters from "BOLT" (`3PG00001 B LT`, `3PG00001 B O T`).
fn name_bolt(row: &mut UnifiedStatementRow) -> bool {
    let garbled = BOLT_MERCHANT.is_match(&row.description)
        || row
            .merchant
            .as_deref()
            .is_some_and(|m| BOLT_MERCHANT.is_match(m));
    if !garbled {
        return false;
    }
    row.description = "Bolt".to_string();
    row.merchant = Some("Bolt".to_string());
    true
}

/// A payee the account has categorised the same way at the same amount, again
/// and again, keeps that category over the model's fresh guess.
fn category_from_history(row: &mut UnifiedStatementRow, history: &[PayeeHistoryRow]) -> bool {
    // Stored history keys on `normalize_description(description)`; the model's
    // merchant is its own wording of the payee, so try both spellings.
    let from_description = normalize_description(&row.description);
    let from_merchant = row
        .merchant
        .as_deref()
        .filter(|m| !m.is_empty())
        .map(normalize_description);
    let mut per_category: HashMap<&str, u32> = HashMap::new();
    for h in history.iter().filter(|h| {
        h.amount == row.amount
            && (h.payee == from_description || Some(&h.payee) == from_merchant.as_ref())
    }) {
        *per_category.entry(h.category_id.as_str()).or_default() += h.count;
    }
    let total: u32 = per_category.values().sum();
    if total < MIN_PAYEE_HISTORY {
        return false;
    }
    let Some((&top, &top_count)) = per_category.iter().max_by_key(|(_, count)| **count) else {
        return false;
    };
    if top_count * 4 < total * 3 || row.category_id.as_deref() == Some(top) {
        return false;
    }
    row.category_id = Some(top.to_string());
    row.category_confidence = Some(
        row.category_confidence
            .map_or(HISTORY_OVERRIDE_CONFIDENCE, |c| {
                c.max(HISTORY_OVERRIDE_CONFIDENCE)
            }),
    );
    true
}

/// Money to or from another member of the household stays in the household.
fn household_transfer(row: &mut UnifiedStatementRow, ctx: &GuardContext) -> bool {
    let Some(transfer_id) = ctx.transfer_category_id.as_deref() else {
        return false;
    };
    if row.category_id.as_deref() == Some(transfer_id) {
        return false;
    }
    let text = format!(
        "{} {} {}",
        row.description,
        row.merchant.as_deref().unwrap_or_default(),
        row.notes.as_deref().unwrap_or_default()
    );
    let haystack = words(&text);
    if !ctx
        .other_member_names
        .iter()
        .any(|name| mentions_name(&haystack, name))
    {
        return false;
    }
    row.category_id = Some(transfer_id.to_string());
    row.category_confidence = Some(
        row.category_confidence
            .map_or(HISTORY_OVERRIDE_CONFIDENCE, |c| {
                c.max(HISTORY_OVERRIDE_CONFIDENCE)
            }),
    );
    true
}

// ── Investment events ───────────────────────────────────────────────────────

/// Trim trailing zeros from a decimal figure (`153.6800` becomes `153.68`).
/// Text that is not a decimal is returned unchanged for the preview to reject.
pub fn tidy_decimal(raw: &str) -> String {
    match raw.trim().parse::<Decimal>() {
        Ok(d) => d.normalize().to_string(),
        Err(_) => raw.to_string(),
    }
}

/// The fee to send for an event. Events with no broker fee of their own
/// (a vest, a transfer, a split) store no fee, not a zero one.
pub fn payload_fee(event_type: &str, fee: &str) -> Option<String> {
    let no_fee_event = matches!(
        event_type.trim().to_ascii_lowercase().as_str(),
        "vest" | "transfer" | "split"
    );
    let is_zero = fee.trim().parse::<Decimal>().is_ok_and(|d| d.is_zero());
    if no_fee_event && is_zero {
        None
    } else {
        Some(fee.to_string())
    }
}

/// Tidy the numeric text of parsed events in place.
pub fn tidy_investment_rows(rows: &mut [ParsedInvestmentRow]) {
    for row in rows {
        row.quantity = tidy_decimal(&row.quantity);
        row.price_per_share = tidy_decimal(&row.price_per_share);
        row.fee = tidy_decimal(&row.fee);
        row.total_value = row.total_value.as_deref().map(tidy_decimal);
    }
}

// ── Pence prices ────────────────────────────────────────────────────────────

fn last_unit_price(last: &[HoldingSummary], symbol: &str) -> Option<Decimal> {
    let held = last.iter().find(|h| h.symbol == symbol)?;
    let quantity: Decimal = held.quantity.parse().ok()?;
    let value: Decimal = held.value.as_deref()?.parse().ok()?;
    (quantity > Decimal::ZERO && value > Decimal::ZERO).then(|| value.checked_div(quantity))?
}

enum PriceCheck {
    Fine,
    /// About 100 times the last stored price: pence read as pounds.
    Pence,
    /// Far from the last stored price, but not by a factor of 100.
    Suspect(Decimal),
}

fn check_price(price: Decimal, last_price: Decimal) -> PriceCheck {
    if price <= Decimal::ZERO || last_price <= Decimal::ZERO {
        return PriceCheck::Fine;
    }
    // Checked arithmetic: one absurd row must not panic the endpoint and lose
    // the whole parse (and its model cost). A ratio that will not even divide
    // is out of any range we could judge, so leave it Fine.
    let Some(ratio) = price.checked_div(last_price) else {
        return PriceCheck::Fine;
    };
    if (Decimal::from(PENCE_RATIO_LOW)..=Decimal::from(PENCE_RATIO_HIGH)).contains(&ratio) {
        PriceCheck::Pence
    } else if ratio >= Decimal::from(SUSPECT_RATIO)
        || ratio
            .checked_mul(Decimal::from(SUSPECT_RATIO))
            .is_some_and(|scaled| scaled <= Decimal::ONE)
    {
        PriceCheck::Suspect(ratio)
    } else {
        PriceCheck::Fine
    }
}

/// How far a ratio sits from 1, on whichever side of it it falls.
fn deviation(ratio: Decimal) -> Decimal {
    if ratio >= Decimal::ONE {
        ratio
    } else {
        Decimal::ONE.checked_div(ratio).unwrap_or(Decimal::MAX)
    }
}

/// One line per symbol, keeping the biggest deviation seen for it.
fn push_suspect(suspect: &mut Vec<(String, Decimal)>, symbol: &str, ratio: Decimal) {
    match suspect.iter_mut().find(|(s, _)| s == symbol) {
        Some(entry) => {
            if deviation(ratio) > deviation(entry.1) {
                entry.1 = ratio;
            }
        }
        None => suspect.push((symbol.to_string(), ratio)),
    }
}

/// A ratio as a person reads it: "x50" for fifty times the stored price,
/// "1/23.3" for twenty-odd times too low (never a rounded "x0.0").
fn ratio_label(ratio: Decimal) -> String {
    if ratio >= Decimal::ONE {
        format!("x{}", ratio.round_dp(1))
    } else {
        match Decimal::ONE.checked_div(ratio) {
            Some(times_less) => format!("1/{}", times_less.round_dp(1)),
            None => "far below".to_string(),
        }
    }
}

/// Convert GBP prices about 100 times the last stored unit price back to
/// pounds, and report prices that are far off without changing them.
pub fn fix_pence_prices(
    holdings: &mut [Holding],
    investments: &mut [ParsedInvestmentRow],
    last: &[HoldingSummary],
) -> Vec<String> {
    let mut notes = Vec::new();
    let mut converted: Vec<String> = Vec::new();
    let mut suspect: Vec<(String, Decimal)> = Vec::new();

    for h in holdings.iter_mut() {
        let priced = matches!(
            h.holding_type,
            HoldingType::Stock | HoldingType::Etf | HoldingType::Fund
        );
        let (true, Some(price), Some(last_price)) = (
            priced && h.currency.eq_ignore_ascii_case("GBP"),
            h.price_per_unit,
            last_unit_price(last, &h.symbol),
        ) else {
            continue;
        };
        match check_price(price, last_price) {
            PriceCheck::Pence => {
                let pounds = (price / Decimal::from(100)).normalize();
                h.price_per_unit = Some(pounds);
                if let Some(value) = h.quantity.checked_mul(pounds) {
                    h.value = value;
                }
                converted.push(h.symbol.clone());
            }
            PriceCheck::Suspect(ratio) => push_suspect(&mut suspect, &h.symbol, ratio),
            PriceCheck::Fine => {}
        }
    }

    for row in investments.iter_mut() {
        if !row.currency.eq_ignore_ascii_case("GBP") {
            continue;
        }
        let (Ok(price), Some(last_price)) = (
            row.price_per_share.parse::<Decimal>(),
            last_unit_price(last, &row.symbol),
        ) else {
            continue;
        };
        match check_price(price, last_price) {
            PriceCheck::Pence => {
                row.price_per_share = tidy_decimal(&(price / Decimal::from(100)).to_string());
                converted.push(row.symbol.clone());
            }
            PriceCheck::Suspect(ratio) => push_suspect(&mut suspect, &row.symbol, ratio),
            PriceCheck::Fine => {}
        }
    }

    if !converted.is_empty() {
        converted.sort();
        converted.dedup();
        notes.push(format!(
            "converted a pence price read as pounds to pounds for {} (it was about 100 times the last stored price)",
            converted.join(", ")
        ));
    }
    if !suspect.is_empty() {
        let labels = suspect
            .iter()
            .map(|(symbol, ratio)| format!("{symbol} ({})", ratio_label(*ratio)))
            .collect::<Vec<_>>();
        notes.push(format!(
            "price far from the last stored one, check before importing: {}",
            labels.join(", ")
        ));
    }
    notes
}

// ── Derived balances ────────────────────────────────────────────────────────

/// A balance known to be right: read from a document or already stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceAnchor {
    pub as_of: NaiveDate,
    pub value: Decimal,
}

/// Key a balance series by symbol and sub-account.
pub fn series_key(symbol: &str, sub_account: Option<&str>) -> (String, String) {
    (
        symbol.to_string(),
        sub_account.unwrap_or_default().to_string(),
    )
}

/// How far the first transaction of the upload may sit after the anchor and
/// still count as covering the gap.
const COVERAGE_SLACK_DAYS: i64 = 7;

/// Balances the model marked `derived` that do not follow from the last known
/// balance plus the upload's transactions. Returns each one's index with the
/// reason, so the caller can drop it: a derived figure that does not
/// reconcile must not pass for a trustworthy one.
///
/// A balance is only judged when there is a known earlier balance and the
/// upload's transactions reach back to it. A debt may be stored with either
/// sign, so a debt passes when it reconciles with either.
pub fn unreconciled_derived_balances(
    holdings: &[Holding],
    transactions: &[UnifiedStatementRow],
    stored: &HashMap<(String, String), Vec<BalanceAnchor>>,
) -> Vec<(usize, String)> {
    let earliest_tx = transactions.iter().map(|t| t.date.date()).min();
    let mut findings = Vec::new();

    for (i, h) in holdings.iter().enumerate() {
        let is_balance = matches!(h.holding_type, HoldingType::Cash | HoldingType::Debt);
        if !h.derived || !is_balance {
            continue;
        }
        // Transaction rows carry no sub-account, so a pot's movement cannot be
        // told from the main account's. Rather than judge a pot against the
        // wrong series' totals (and drop a correct balance), leave any
        // sub-account series unjudged.
        if h.sub_account.is_some() {
            continue;
        }
        let key = series_key(&h.symbol, h.sub_account.as_deref());
        let day = h.as_of.date();

        let explicit = holdings
            .iter()
            .filter(|o| {
                !o.derived
                    && series_key(&o.symbol, o.sub_account.as_deref()) == key
                    && o.as_of.date() < day
            })
            .map(|o| BalanceAnchor {
                as_of: o.as_of.date(),
                value: o.value,
            });
        let from_store = stored
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|a| a.as_of < day)
            .cloned();
        let Some(anchor) = explicit.chain(from_store).max_by_key(|a| a.as_of) else {
            continue;
        };
        let covered = earliest_tx
            .is_some_and(|first| first <= anchor.as_of + Duration::days(COVERAGE_SLACK_DAYS));
        if !covered {
            continue;
        }

        let movement: Decimal = transactions
            .iter()
            .filter(|t| {
                t.currency.eq_ignore_ascii_case(&h.currency)
                    && t.date.date() > anchor.as_of
                    && t.date.date() <= day
            })
            .map(|t| t.amount)
            .sum();
        let expected = (anchor.value + movement).round_dp(2);
        let mirrored = (anchor.value - movement).round_dp(2);
        let value = h.value.round_dp(2);
        let reconciles =
            value == expected || (h.holding_type == HoldingType::Debt && value == mirrored);
        if !reconciles {
            findings.push((
                i,
                format!(
                    "dropped derived {} balance for {day}: it gave {value}, but the balance of {} on {} plus the transactions in between makes {expected}",
                    h.symbol, anchor.value, anchor.as_of
                ),
            ));
        }
    }
    findings
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("{s}T00:00:00"), "%Y-%m-%dT%H:%M:%S").unwrap()
    }

    fn tx(date: &str, description: &str, amount: &str) -> UnifiedStatementRow {
        UnifiedStatementRow {
            date: dt(date),
            description: description.to_string(),
            amount: dec(amount),
            currency: "GBP".to_string(),
            fitid: None,
            category: None,
            merchant: None,
            counterparty: None,
            transaction_type: None,
            balance_after: None,
            notes: None,
            reference: None,
            row_confidence: 0.95,
            category_id: Some("model".to_string()),
            category_confidence: Some(0.8),
            source_file: None,
        }
    }

    fn holding(symbol: &str, ty: HoldingType, value: &str, as_of: &str, derived: bool) -> Holding {
        Holding {
            account_id: "acct".to_string(),
            symbol: symbol.to_string(),
            name: symbol.to_string(),
            holding_type: ty,
            quantity: Decimal::ZERO,
            price_per_unit: None,
            value: dec(value),
            currency: "GBP".to_string(),
            as_of: dt(as_of),
            short_name: None,
            sub_account: None,
            is_closed: false,
            derived,
            source_document_ids: Vec::new(),
            source_file: None,
        }
    }

    fn history(payee: &str, amount: &str, category: &str, count: u32) -> PayeeHistoryRow {
        PayeeHistoryRow {
            payee: normalize_description(payee),
            amount: dec(amount),
            category_id: category.to_string(),
            count,
        }
    }

    fn node(id: &str, name: &str, ty: CategoryType, children: Vec<CategoryNode>) -> CategoryNode {
        CategoryNode {
            id: id.to_string(),
            name: name.to_string(),
            description: None,
            category_type: ty,
            children,
        }
    }

    #[test]
    fn transfer_category_is_the_only_internal_transfer_leaf_or_the_one_named_transfers() {
        let tree = vec![
            node("food", "Food", CategoryType::Spending, vec![]),
            node(
                "t",
                "Money moves",
                CategoryType::InternalTransfer,
                vec![node(
                    "tr",
                    "Transfers",
                    CategoryType::InternalTransfer,
                    vec![],
                )],
            ),
        ];
        assert_eq!(transfer_category_id(&tree).as_deref(), Some("tr"));

        let two = vec![
            node(
                "a",
                "Savings Transfer",
                CategoryType::InternalTransfer,
                vec![],
            ),
            node(
                "b",
                "Investment Transfer",
                CategoryType::InternalTransfer,
                vec![],
            ),
        ];
        assert_eq!(transfer_category_id(&two), None);
        let named = vec![
            node(
                "a",
                "Savings Transfer",
                CategoryType::InternalTransfer,
                vec![],
            ),
            node("b", "transfers", CategoryType::InternalTransfer, vec![]),
        ];
        assert_eq!(transfer_category_id(&named).as_deref(), Some("b"));
    }

    #[test]
    fn household_splits_holders_from_other_members_and_reads_aliases() {
        let profiles = vec![
            ("ada".to_string(), "Ada".to_string()),
            ("sam".to_string(), "Sam".to_string()),
            ("kid".to_string(), "Kid".to_string()),
        ];
        let h = resolve_household(
            &profiles,
            &["sam".to_string()],
            Some("ada:Ada Bakare|ADAOLA BAKARE;sam:SAMUEL IWEBACHA;ghost:Nobody Here"),
        );
        // A bare single-word display name whose profile has a fuller alias is
        // not registered at all: it matches too loosely. Without an alias, the
        // display name is what we have, and then only whole words match.
        assert_eq!(h.holder_names, vec!["SAMUEL IWEBACHA"]);
        assert_eq!(
            h.other_member_names,
            vec!["Ada Bakare", "ADAOLA BAKARE", "Kid"]
        );
    }

    #[test]
    fn mentions_name_needs_every_part_and_only_borrows_tokens_for_long_parts() {
        let hay = words("FROM ADAOLA BAKARE TO SAMUEL IWEBACHA");
        assert!(mentions_name(&hay, "Samuel Iwebach")); // long part inside a longer token
        assert!(mentions_name(
            &words("PAYMENT TO SAM IWEBACHA"),
            "Sam Iwebach"
        ));
        assert!(!mentions_name(&hay, "Sam Bakare"), "no whole word for sam");
        assert!(!mentions_name(&hay, "Ada Olowe"), "no whole word for ada");
        let shop = words("IWEBACHA CREATIVE STUDIO");
        assert!(
            !mentions_name(&shop, "Sam Iwebach"),
            "a business named after a word is not the person"
        );
    }

    #[test]
    fn a_long_part_does_not_fire_inside_an_unrelated_word() {
        assert!(
            !mentions_name(&words("WHSMITH PETERBOROUGH STN"), "Peter Smith"),
            "both parts sit inside unrelated words, nothing anchors the name"
        );
        assert!(!mentions_name(&words("PETERBOROUGH CITY COUNCIL"), "Peter"));
        assert!(!mentions_name(&words("DANIELS PLUMBING"), "Daniel"));
        assert!(!mentions_name(&words("JAMESONS BAR"), "James"));
        assert!(
            mentions_name(
                &words("TRANSFER TO SAMUEL IWEBACHA FOR THE RENT"),
                "Samuel Iwebach"
            ),
            "samuel anchors the name, so iwebach may prefix iwebacha"
        );
    }

    #[test]
    fn short_member_names_do_not_hijack_merchants_that_contain_them() {
        let ctx = GuardContext {
            other_member_names: vec!["Ada".to_string(), "Kola".to_string()],
            transfer_category_id: Some("transfers".to_string()),
            ..Default::default()
        };
        let mut rows = vec![
            tx("2026-11-01", "ADAGIO CINEMA LEEDS", "-14"),
            tx("2026-11-02", "ADAMANT SECURITY LTD", "-30"),
            tx("2026-11-03", "SKOLAWORKS SUPPLIES", "-9"),
        ];
        assert_eq!(
            apply_transaction_guards(&mut rows, &ctx).household_transfers,
            0
        );
        for row in &rows {
            assert_eq!(row.category_id.as_deref(), Some("model"));
        }
        let mut real = vec![tx("2026-11-04", "PAYMENT TO ADA BAKARE", "-50")];
        assert_eq!(
            apply_transaction_guards(&mut real, &ctx).household_transfers,
            1
        );
    }

    #[test]
    fn household_member_counterparty_becomes_a_transfer_but_the_holder_does_not() {
        let ctx = GuardContext {
            other_member_names: vec!["Samuel Iwebach".to_string()],
            transfer_category_id: Some("transfers".to_string()),
            ..Default::default()
        };
        let mut rows = vec![
            tx("2026-09-07", "FROM SAMUEL IWEBACHA OYELARAN TO ADA", "2000"),
            tx("2026-09-08", "REFUND FROM SOMEONE ELSE", "10"),
        ];
        rows[1].notes = Some("TO ADA BAKARE".to_string());
        let report = apply_transaction_guards(&mut rows, &ctx);
        assert_eq!(report.household_transfers, 1);
        assert_eq!(rows[0].category_id.as_deref(), Some("transfers"));
        assert_eq!(rows[1].category_id.as_deref(), Some("model"));
    }

    #[test]
    fn household_rule_is_off_without_a_transfer_category() {
        let ctx = GuardContext {
            other_member_names: vec!["Samuel Iwebach".to_string()],
            ..Default::default()
        };
        let mut rows = vec![tx("2026-09-07", "SAMUEL IWEBACHA", "5")];
        assert_eq!(
            apply_transaction_guards(&mut rows, &ctx).household_transfers,
            0
        );
    }

    #[test]
    fn bank_name_description_is_replaced_by_the_remarks() {
        let ctx = GuardContext {
            institution: "GT Bank".to_string(),
            ..Default::default()
        };
        let mut rows = vec![
            tx("2026-10-30", "GTBank", "-18"),
            tx("2026-10-31", "Spotify", "-2500"),
        ];
        rows[0].notes =
            Some("VALUE ADDED TAX   SMS ALERT CHARGE FOR 28-SEP-26 TO 28-OCT-26".to_string());
        rows[1].notes = Some("POSWEB PURCHASE".to_string());
        let report = apply_transaction_guards(&mut rows, &ctx);
        assert_eq!(report.descriptions_from_remarks, 1);
        assert_eq!(
            rows[0].description,
            "VALUE ADDED TAX SMS ALERT CHARGE FOR 28-SEP-26 TO 28-OCT-26"
        );
        assert_eq!(rows[1].description, "Spotify");
    }

    #[test]
    fn bank_name_as_merchant_is_dropped_and_long_remarks_are_cut_at_a_word() {
        let ctx = GuardContext {
            institution: "GTBank".to_string(),
            ..Default::default()
        };
        let mut rows = vec![tx("2026-10-30", "Withholding tax", "-1")];
        rows[0].merchant = Some("GTBank".to_string());
        rows[0].notes = Some(format!("WITHHOLDING TAX {}", "word ".repeat(30)));
        apply_transaction_guards(&mut rows, &ctx);
        assert!(rows[0].merchant.is_none());
        assert!(rows[0].description.starts_with("WITHHOLDING TAX word"));
        assert!(rows[0].description.chars().count() <= REMARKS_DESCRIPTION_CHARS);
        assert!(!rows[0].description.ends_with(' '));
    }

    #[test]
    fn bank_name_without_remarks_is_left_alone() {
        let ctx = GuardContext {
            institution: "GTBank".to_string(),
            ..Default::default()
        };
        let mut rows = vec![tx("2026-10-30", "GTBank", "-1")];
        assert_eq!(
            apply_transaction_guards(&mut rows, &ctx).descriptions_from_remarks,
            0
        );
    }

    #[test]
    fn garbled_bolt_strings_are_named_bolt() {
        let mut rows = vec![
            tx("2026-09-03", "3PG00001 BLT - Web Purchase", "-50"),
            tx("2026-09-04", "3PG00001 B  O T", "-1800"),
            tx("2026-09-05", "3PG00001 Spotify", "-1"),
        ];
        let report = apply_transaction_guards(&mut rows, &GuardContext::default());
        assert_eq!(report.bolt_rows, 2);
        assert_eq!(rows[0].description, "Bolt");
        assert_eq!(rows[1].merchant.as_deref(), Some("Bolt"));
        assert_eq!(rows[2].description, "3PG00001 Spotify");
    }

    #[test]
    fn history_beats_the_model_for_a_payee_at_a_fixed_amount() {
        let ctx = GuardContext {
            payee_history: vec![
                history("Pinnacle Housing", "-200.00", "bills", 22),
                history("Clubwise", "-45.00", "bills", 3),
                history("Help to Buy", "-1.00", "borrowing", 4),
                history("Help to Buy", "-1.00", "savings", 1),
                history("Wesley Fenn", "-80.00", "personal-care", 1),
            ],
            ..Default::default()
        };
        let mut rows = vec![
            tx("2026-10-30", "Pinnacle Housing", "-200.00"),
            tx("2026-11-02", "CLUBWISE", "-45.00"),
            tx("2026-11-02", "Help to Buy", "-1.00"),
            tx("2026-12-04", "Wesley Fenn", "-80.00"),
            tx("2026-12-05", "Pinnacle Housing", "-300.00"),
        ];
        let report = apply_transaction_guards(&mut rows, &ctx);
        assert_eq!(report.categories_from_history, 3);
        assert_eq!(rows[0].category_id.as_deref(), Some("bills"));
        assert_eq!(rows[1].category_id.as_deref(), Some("bills"));
        assert_eq!(rows[2].category_id.as_deref(), Some("borrowing"));
        assert_eq!(rows[0].category_confidence, Some(0.9));
        assert_eq!(
            rows[3].category_id.as_deref(),
            Some("model"),
            "one past row is no pattern"
        );
        assert_eq!(
            rows[4].category_id.as_deref(),
            Some("model"),
            "a different amount is a different payment"
        );
    }

    /// Stored history keys on the description; when the model also fills a
    /// shorter merchant, matching only the merchant would never fire, which
    /// is the fault the guard was written for.
    #[test]
    fn history_fires_through_the_description_when_the_merchant_reads_differently() {
        let ctx = GuardContext {
            payee_history: vec![history("Pinnacle Housing", "-200.00", "bills", 3)],
            ..Default::default()
        };
        let mut rows = vec![tx("2026-12-01", "PINNACLE HOUSING", "-200.00")];
        rows[0].merchant = Some("Pinnacle".to_string());
        assert_eq!(
            apply_transaction_guards(&mut rows, &ctx).categories_from_history,
            1
        );
        assert_eq!(rows[0].category_id.as_deref(), Some("bills"));
    }

    #[test]
    fn split_history_is_not_a_pattern() {
        let ctx = GuardContext {
            payee_history: vec![
                history("Gym", "-30", "sport", 3),
                history("Gym", "-30", "bills", 3),
            ],
            ..Default::default()
        };
        let mut rows = vec![tx("2026-11-02", "Gym", "-30")];
        assert_eq!(
            apply_transaction_guards(&mut rows, &ctx).categories_from_history,
            0
        );
    }

    #[test]
    fn decimal_text_is_tidied_and_garbage_is_left_for_the_preview() {
        assert_eq!(tidy_decimal("153.6800"), "153.68");
        assert_eq!(tidy_decimal("178.9050"), "178.905");
        assert_eq!(tidy_decimal("100"), "100");
        assert_eq!(tidy_decimal("n/a"), "n/a");
    }

    #[test]
    fn zero_fees_are_dropped_only_for_events_without_a_broker_fee() {
        assert_eq!(payload_fee("transfer", "0"), None);
        assert_eq!(payload_fee("vest", "0.00"), None);
        assert_eq!(payload_fee("transfer", "0.5"), Some("0.5".to_string()));
        assert_eq!(payload_fee("buy", "0"), Some("0".to_string()));
        assert_eq!(payload_fee("withhold", "0.07"), Some("0.07".to_string()));
    }

    fn last_holding(symbol: &str, quantity: &str, value: &str) -> HoldingSummary {
        HoldingSummary {
            account_id: "acct".to_string(),
            symbol: symbol.to_string(),
            name: symbol.to_string(),
            holding_type: "etf".to_string(),
            quantity: quantity.to_string(),
            currency: "GBP".to_string(),
            value: Some(value.to_string()),
            as_of: None,
        }
    }

    fn priced(symbol: &str, quantity: &str, price: &str, currency: &str) -> Holding {
        let mut h = holding(symbol, HoldingType::Etf, "0", "2026-10-31", false);
        h.quantity = dec(quantity);
        h.price_per_unit = Some(dec(price));
        h.value = dec(quantity) * dec(price);
        h.currency = currency.to_string();
        h
    }

    #[test]
    fn pence_price_is_converted_and_the_value_follows() {
        let last = vec![last_holding("FWRG", "120", "6000.00")];
        let mut holdings = vec![priced("FWRG", "120", "5000", "GBP")];
        let notes = fix_pence_prices(&mut holdings, &mut [], &last);
        assert_eq!(holdings[0].price_per_unit, Some(dec("50")));
        assert_eq!(holdings[0].value, dec("120") * dec("50"));
        assert!(notes[0].contains("FWRG"));
    }

    #[test]
    fn right_prices_other_currencies_and_unknown_symbols_are_untouched() {
        let last = vec![last_holding("FWRG", "120", "6000.00")];
        let mut holdings = vec![
            priced("FWRG", "120", "50.5", "GBP"),
            priced("FWRG", "120", "5000", "USD"),
            priced("NEW", "1", "5000", "GBP"),
        ];
        let notes = fix_pence_prices(&mut holdings, &mut [], &last);
        assert!(notes.is_empty());
        assert_eq!(holdings[0].price_per_unit, Some(dec("50.5")));
        assert_eq!(holdings[1].price_per_unit, Some(dec("5000")));
        assert_eq!(holdings[2].price_per_unit, Some(dec("5000")));
    }

    #[test]
    fn an_event_price_about_100_times_the_last_one_is_converted_to_pounds() {
        let last = vec![last_holding("FWRG", "100", "5000")];
        let mut rows = vec![event("FWRG", "5000")];
        let notes = fix_pence_prices(&mut [], &mut rows, &last);
        assert_eq!(rows[0].price_per_share, "50");
        assert!(notes[0].contains("converted"), "{}", notes[0]);
    }

    /// The ratio maths must not panic: one absurd row would lose the whole
    /// parse (and what it cost) to a 500. Checked arithmetic leaves it alone.
    #[test]
    fn an_absurd_price_or_quantity_is_left_alone_instead_of_panicking() {
        let last = vec![last_holding(
            "FWRG",
            "0.0000000001",
            "5000000000000000000000000000",
        )];
        let mut holdings = vec![priced("FWRG", "10", "35", "GBP")];
        let notes = fix_pence_prices(&mut holdings, &mut [], &last);
        assert!(notes.is_empty());
        assert_eq!(holdings[0].price_per_unit, Some(dec("35")));
        assert!(matches!(
            check_price(dec("5000000000000000000000000000"), dec("0.0000000001")),
            PriceCheck::Fine
        ));
    }

    #[test]
    fn a_suspect_symbol_is_reported_once_with_its_biggest_deviation() {
        let last = vec![last_holding("FWRG", "10", "70")]; // 7 each
        let mut holdings = vec![
            priced("FWRG", "10", "200", "GBP"),
            priced("FWRG", "10", "350", "GBP"),
        ];
        let notes = fix_pence_prices(&mut holdings, &mut [], &last);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert_eq!(notes[0].matches("FWRG").count(), 1, "{}", notes[0]);
        assert!(notes[0].contains("(x50)"), "{}", notes[0]);

        let mut small = vec![priced("FWRG", "10", "0.30", "GBP")];
        let notes = fix_pence_prices(&mut small, &mut [], &last);
        assert_eq!(small[0].price_per_unit, Some(dec("0.30")));
        assert!(notes[0].contains("(1/23.3)"), "{}", notes[0]);
    }

    #[test]
    fn a_price_far_off_but_not_by_100_is_reported_not_changed() {
        let last = vec![last_holding("FWRG", "10", "70")];
        let mut holdings = vec![
            priced("FWRG", "10", "700", "GBP"),
            priced("FWRG", "10", "7", "GBP"),
        ];
        let mut flagged = holdings.clone();
        let notes = fix_pence_prices(&mut holdings, &mut [], &last);
        assert_eq!(holdings[0].price_per_unit, Some(dec("7")), "x100 is pence");
        assert!(notes[0].contains("converted"));
        flagged[0].price_per_unit = Some(dec("200"));
        flagged.truncate(1);
        let notes = fix_pence_prices(&mut flagged, &mut [], &last);
        assert_eq!(flagged[0].price_per_unit, Some(dec("200")));
        assert!(notes[0].contains("check before importing"));
    }

    fn event(symbol: &str, price: &str) -> ParsedInvestmentRow {
        ParsedInvestmentRow {
            event_type: "buy".to_string(),
            symbol: symbol.to_string(),
            date: "2026-11-12T00:00:00".to_string(),
            quantity: "10".to_string(),
            price_per_share: price.to_string(),
            total_value: None,
            fee: "0".to_string(),
            currency: "GBP".to_string(),
            fee_currency: None,
            notes: None,
            row_confidence: 0.95,
            source_file: None,
        }
    }

    #[test]
    fn an_event_price_far_off_but_not_by_100_is_reported_not_changed() {
        let last = vec![last_holding("FWRG", "10", "70")];
        let mut rows = vec![event("FWRG", "200")];
        let notes = fix_pence_prices(&mut [], &mut rows, &last);
        assert_eq!(rows[0].price_per_share, "200");
        assert!(notes[0].contains("check before importing"));
        assert!(notes[0].contains("FWRG (x28.6)"), "{}", notes[0]);
    }

    fn cash(value: &str, as_of: &str, derived: bool) -> Holding {
        holding("_CASH", HoldingType::Cash, value, as_of, derived)
    }

    fn stored_anchor(as_of: &str, value: &str) -> HashMap<(String, String), Vec<BalanceAnchor>> {
        HashMap::from([(
            series_key("_CASH", None),
            vec![BalanceAnchor {
                as_of: dt(as_of).date(),
                value: dec(value),
            }],
        )])
    }

    #[test]
    fn derived_balance_that_follows_the_last_balance_and_transactions_is_kept() {
        let txs = vec![
            tx("2026-11-12", "Salary", "11000"),
            tx("2026-11-25", "Transfer", "-6500"),
        ];
        let holdings = vec![cash("9500", "2026-11-30", true)];
        let stored = stored_anchor("2026-11-11", "5000");
        assert!(unreconciled_derived_balances(&holdings, &txs, &stored).is_empty());
    }

    #[test]
    fn derived_balance_off_by_a_pound_is_flagged_with_the_expected_figure() {
        let txs = vec![
            tx("2026-11-12", "Salary", "11000"),
            tx("2026-11-25", "Transfer", "-6500"),
            tx("2026-12-01", "Help to Buy", "-1"),
        ];
        let holdings = vec![cash("9499", "2026-11-30", true)];
        let stored = stored_anchor("2026-11-11", "5000");
        let found = unreconciled_derived_balances(&holdings, &txs, &stored);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 0);
        assert!(found[0].1.contains("9500"), "{}", found[0].1);
    }

    /// A pot is a separate balance series, but transaction rows carry no
    /// sub-account: judging the pot on the main account's spending would drop
    /// a correct derived figure. It stays unjudged; the main series still is.
    #[test]
    fn a_derived_pot_balance_is_not_judged_on_the_main_account_transactions() {
        let mut pot = holding("_CASH", HoldingType::Cash, "500", "2026-11-30", true);
        pot.sub_account = Some("savings".to_string());
        let txs = vec![tx("2026-11-15", "Spend", "-100")];
        let stored = HashMap::from([
            (
                series_key("_CASH", Some("savings")),
                vec![BalanceAnchor {
                    as_of: dt("2026-11-11").date(),
                    value: dec("500"),
                }],
            ),
            (
                series_key("_CASH", None),
                vec![BalanceAnchor {
                    as_of: dt("2026-11-11").date(),
                    value: dec("500"),
                }],
            ),
        ]);

        let main = cash("400", "2026-11-30", true);
        assert!(
            unreconciled_derived_balances(&[pot.clone(), main], &txs, &stored).is_empty(),
            "the pot's 500 is not made to pay for the main account's -100"
        );

        let wrong = cash("390", "2026-11-30", true);
        let found = unreconciled_derived_balances(&[pot, wrong], &txs, &stored);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, 1, "the main series is still judged");
    }

    #[test]
    fn balances_read_from_the_document_or_without_an_anchor_are_never_judged() {
        let txs = vec![tx("2026-11-25", "Salary", "100")];
        let stored = stored_anchor("2026-11-11", "5000");
        assert!(
            unreconciled_derived_balances(&[cash("1", "2026-11-30", false)], &txs, &stored)
                .is_empty()
        );
        assert!(
            unreconciled_derived_balances(&[cash("1", "2026-11-30", true)], &txs, &HashMap::new())
                .is_empty()
        );
    }

    #[test]
    fn a_balance_is_not_judged_when_the_upload_does_not_reach_back_to_the_anchor() {
        let txs = vec![tx("2026-11-25", "Salary", "100")];
        let stored = stored_anchor("2026-09-01", "5000");
        assert!(
            unreconciled_derived_balances(&[cash("1", "2026-11-30", true)], &txs, &stored)
                .is_empty()
        );
    }

    #[test]
    fn explicit_statement_balance_in_the_same_upload_anchors_a_derived_one() {
        let txs = vec![tx("2026-11-20", "Spend", "-100")];
        let holdings = vec![
            cash("1000", "2026-11-15", false),
            cash("900", "2026-11-30", true),
            cash("950", "2026-12-31", true),
        ];
        let found = unreconciled_derived_balances(&holdings, &txs, &HashMap::new());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, 2);
    }

    #[test]
    fn a_debt_may_reconcile_with_either_sign() {
        let mut d = holding("_CASH", HoldingType::Debt, "13000", "2026-11-30", true);
        d.currency = "GBP".to_string();
        let txs = vec![tx("2026-11-20", "Interest", "-2600")];
        let stored = stored_anchor("2026-11-15", "10400");
        assert!(unreconciled_derived_balances(&[d.clone()], &txs, &stored).is_empty());
        let negative = HashMap::from([(
            series_key("_CASH", None),
            vec![BalanceAnchor {
                as_of: dt("2026-11-15").date(),
                value: dec("-10400"),
            }],
        )]);
        d.value = dec("-13000");
        assert!(unreconciled_derived_balances(&[d], &txs, &negative).is_empty());
    }
}
