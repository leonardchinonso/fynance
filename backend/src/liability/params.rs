//! The statutory parameters the liability computation reads from `tax_config`
//! (`kind = 'income'`, one row per key per tax year). The catalogue below is
//! the single list of keys: the seed in `db/sql/schema.sql`, the PUT
//! validation and [`IncomeTaxParams::resolve`] all agree with it.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::liability::types::ParameterLine;
use crate::model::TaxConfigEntry;

/// The `tax_config.kind` that carries these parameters.
pub const INCOME_KIND: &str = "income";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    Amount,
    Rate,
}

pub struct ParamDef {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: ParamKind,
}

const fn amount(key: &'static str, label: &'static str) -> ParamDef {
    ParamDef {
        key,
        label,
        kind: ParamKind::Amount,
    }
}

const fn rate(key: &'static str, label: &'static str) -> ParamDef {
    ParamDef {
        key,
        label,
        kind: ParamKind::Rate,
    }
}

pub const CATALOGUE: &[ParamDef] = &[
    amount("personal_allowance", "Personal allowance"),
    amount(
        "pa_taper_threshold",
        "Income above which the personal allowance tapers",
    ),
    rate(
        "pa_taper_rate",
        "Personal allowance lost per pound above the threshold",
    ),
    amount("basic_rate_limit", "Basic rate band (taxable income)"),
    amount(
        "higher_rate_limit",
        "Top of the higher rate band (taxable income)",
    ),
    rate("basic_rate", "Basic rate"),
    rate("higher_rate", "Higher rate"),
    rate("additional_rate", "Additional rate"),
    amount("savings_starting_rate_limit", "Savings starting rate band"),
    rate("savings_starting_rate", "Savings starting rate"),
    rate("savings_basic_rate", "Savings basic rate"),
    rate("savings_higher_rate", "Savings higher rate"),
    rate("savings_additional_rate", "Savings additional rate"),
    amount(
        "psa_basic",
        "Personal savings allowance, basic rate taxpayer",
    ),
    amount(
        "psa_higher",
        "Personal savings allowance, higher rate taxpayer",
    ),
    amount(
        "psa_additional",
        "Personal savings allowance, additional rate taxpayer",
    ),
    amount("dividend_allowance", "Dividend allowance"),
    rate("dividend_ordinary_rate", "Dividend ordinary rate"),
    rate("dividend_upper_rate", "Dividend upper rate"),
    rate("dividend_additional_rate", "Dividend additional rate"),
    amount(
        "class4_lower_profits_limit",
        "Class 4 NIC lower profits limit",
    ),
    amount(
        "class4_upper_profits_limit",
        "Class 4 NIC upper profits limit",
    ),
    rate("class4_main_rate", "Class 4 NIC main rate"),
    rate(
        "class4_additional_rate",
        "Class 4 NIC rate above the upper limit",
    ),
    amount(
        "poa_threshold",
        "Payments on account threshold (bill after tax at source)",
    ),
    rate(
        "poa_deducted_at_source_fraction",
        "Share of the bill taken at source that avoids payments on account",
    ),
];

pub fn def_for(key: &str) -> Option<&'static ParamDef> {
    CATALOGUE.iter().find(|d| d.key == key)
}

/// A resolved parameter set for one tax year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomeTaxParams {
    pub personal_allowance: Decimal,
    pub pa_taper_threshold: Decimal,
    pub pa_taper_rate: Decimal,
    pub basic_rate_limit: Decimal,
    pub higher_rate_limit: Decimal,
    pub basic_rate: Decimal,
    pub higher_rate: Decimal,
    pub additional_rate: Decimal,
    pub savings_starting_rate_limit: Decimal,
    pub savings_starting_rate: Decimal,
    pub savings_basic_rate: Decimal,
    pub savings_higher_rate: Decimal,
    pub savings_additional_rate: Decimal,
    pub psa_basic: Decimal,
    pub psa_higher: Decimal,
    pub psa_additional: Decimal,
    pub dividend_allowance: Decimal,
    pub dividend_ordinary_rate: Decimal,
    pub dividend_upper_rate: Decimal,
    pub dividend_additional_rate: Decimal,
    pub class4_lower_profits_limit: Decimal,
    pub class4_upper_profits_limit: Decimal,
    pub class4_main_rate: Decimal,
    pub class4_additional_rate: Decimal,
    pub poa_threshold: Decimal,
    pub poa_deducted_at_source_fraction: Decimal,
}

impl IncomeTaxParams {
    /// Build the set from a year's `tax_config` entries. Every catalogue key
    /// must be present; the error lists the ones that are not, in catalogue
    /// order. When a key has several rows the latest `valid_from` wins.
    pub fn resolve(entries: &[TaxConfigEntry]) -> Result<Self, Vec<String>> {
        let mut values: HashMap<&str, (&str, Decimal)> = HashMap::new();
        for e in entries.iter().filter(|e| e.kind == INCOME_KIND) {
            let Some(def) = def_for(&e.rate_kind) else {
                continue;
            };
            let value = match def.kind {
                ParamKind::Amount => e.amount,
                ParamKind::Rate => e.rate,
            };
            let Some(value) = value else { continue };
            let newer = values
                .get(def.key)
                .is_none_or(|(from, _)| e.valid_from.as_str() >= *from);
            if newer {
                values.insert(def.key, (e.valid_from.as_str(), value));
            }
        }

        let missing: Vec<String> = CATALOGUE
            .iter()
            .filter(|d| !values.contains_key(d.key))
            .map(|d| d.key.to_string())
            .collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        let get = |key: &str| values[key].1;

        Ok(Self {
            personal_allowance: get("personal_allowance"),
            pa_taper_threshold: get("pa_taper_threshold"),
            pa_taper_rate: get("pa_taper_rate"),
            basic_rate_limit: get("basic_rate_limit"),
            higher_rate_limit: get("higher_rate_limit"),
            basic_rate: get("basic_rate"),
            higher_rate: get("higher_rate"),
            additional_rate: get("additional_rate"),
            savings_starting_rate_limit: get("savings_starting_rate_limit"),
            savings_starting_rate: get("savings_starting_rate"),
            savings_basic_rate: get("savings_basic_rate"),
            savings_higher_rate: get("savings_higher_rate"),
            savings_additional_rate: get("savings_additional_rate"),
            psa_basic: get("psa_basic"),
            psa_higher: get("psa_higher"),
            psa_additional: get("psa_additional"),
            dividend_allowance: get("dividend_allowance"),
            dividend_ordinary_rate: get("dividend_ordinary_rate"),
            dividend_upper_rate: get("dividend_upper_rate"),
            dividend_additional_rate: get("dividend_additional_rate"),
            class4_lower_profits_limit: get("class4_lower_profits_limit"),
            class4_upper_profits_limit: get("class4_upper_profits_limit"),
            class4_main_rate: get("class4_main_rate"),
            class4_additional_rate: get("class4_additional_rate"),
            poa_threshold: get("poa_threshold"),
            poa_deducted_at_source_fraction: get("poa_deducted_at_source_fraction"),
        })
    }

    /// Every parameter with its label, in catalogue order, for the response.
    pub fn lines(&self) -> Vec<ParameterLine> {
        let values = [
            self.personal_allowance,
            self.pa_taper_threshold,
            self.pa_taper_rate,
            self.basic_rate_limit,
            self.higher_rate_limit,
            self.basic_rate,
            self.higher_rate,
            self.additional_rate,
            self.savings_starting_rate_limit,
            self.savings_starting_rate,
            self.savings_basic_rate,
            self.savings_higher_rate,
            self.savings_additional_rate,
            self.psa_basic,
            self.psa_higher,
            self.psa_additional,
            self.dividend_allowance,
            self.dividend_ordinary_rate,
            self.dividend_upper_rate,
            self.dividend_additional_rate,
            self.class4_lower_profits_limit,
            self.class4_upper_profits_limit,
            self.class4_main_rate,
            self.class4_additional_rate,
            self.poa_threshold,
            self.poa_deducted_at_source_fraction,
        ];
        CATALOGUE
            .iter()
            .zip(values)
            .map(|(d, v)| ParameterLine {
                key: d.key.to_string(),
                label: d.label.to_string(),
                amount: (d.kind == ParamKind::Amount).then_some(v),
                rate: (d.kind == ParamKind::Rate).then_some(v),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn entry(key: &str, value: &str, from: &str) -> TaxConfigEntry {
        let kind = def_for(key).map(|d| d.kind).unwrap_or(ParamKind::Amount);
        TaxConfigEntry {
            tax_year: "2025-26".to_string(),
            kind: INCOME_KIND.to_string(),
            rate_kind: key.to_string(),
            valid_from: from.to_string(),
            valid_to: "2026-04-05".to_string(),
            amount: (kind == ParamKind::Amount).then(|| d(value)),
            rate: (kind == ParamKind::Rate).then(|| d(value)),
            updated_at: None,
        }
    }

    fn full_set() -> Vec<TaxConfigEntry> {
        CATALOGUE
            .iter()
            .map(|def| entry(def.key, "1", "2025-04-06"))
            .collect()
    }

    #[test]
    fn resolves_a_complete_set_and_lists_every_parameter() {
        let params = IncomeTaxParams::resolve(&full_set()).expect("complete");
        assert_eq!(params.lines().len(), CATALOGUE.len());
        assert_eq!(params.lines()[0].key, "personal_allowance");
    }

    #[test]
    fn names_every_missing_key() {
        let entries: Vec<_> = full_set()
            .into_iter()
            .filter(|e| e.rate_kind != "dividend_allowance" && e.rate_kind != "psa_basic")
            .collect();
        let missing = IncomeTaxParams::resolve(&entries).expect_err("incomplete");
        assert_eq!(missing, vec!["psa_basic", "dividend_allowance"]);
    }

    #[test]
    fn the_latest_valid_from_wins() {
        let mut entries = full_set();
        entries.push(entry("personal_allowance", "9", "2025-10-01"));
        let params = IncomeTaxParams::resolve(&entries).expect("complete");
        assert_eq!(params.personal_allowance, d("9"));
    }

    #[test]
    fn ignores_rows_of_other_kinds() {
        let mut entries = full_set();
        entries.push(TaxConfigEntry {
            kind: "aea".to_string(),
            rate_kind: String::new(),
            ..entry("personal_allowance", "5", "2025-04-06")
        });
        assert!(IncomeTaxParams::resolve(&entries).is_ok());
    }
}
