//! The statutory pension parameters the report reads from `tax_config`
//! (`kind = 'pension'`, one row per key per tax year). The catalogue below is
//! the single list of keys: the seed in `db/sql/schema.sql` and
//! [`PensionParams::resolve`] both agree with it.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::model::TaxConfigEntry;

/// The `tax_config.kind` that carries these parameters.
pub const PENSION_KIND: &str = "pension";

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
    amount("pension_annual_allowance", "Annual allowance"),
    amount(
        "pension_taper_threshold_income",
        "Threshold income above which the taper is assessed",
    ),
    amount(
        "pension_taper_threshold_adjusted",
        "Adjusted income above which the allowance is reduced",
    ),
    rate(
        "pension_taper_rate",
        "Allowance lost per pound of adjusted income above the limit",
    ),
    amount(
        "pension_taper_minimum_allowance",
        "Minimum tapered annual allowance",
    ),
    amount(
        "pension_lump_sum_allowance",
        "Lump sum allowance (maximum tax-free cash)",
    ),
];

pub fn def_for(key: &str) -> Option<&'static ParamDef> {
    CATALOGUE.iter().find(|d| d.key == key)
}

/// A resolved parameter set for one tax year.
#[derive(Debug, Clone, PartialEq)]
pub struct PensionParams {
    pub annual_allowance: Decimal,
    pub taper_threshold_income: Decimal,
    pub taper_threshold_adjusted: Decimal,
    pub taper_rate: Decimal,
    pub taper_minimum_allowance: Decimal,
    pub lump_sum_allowance: Decimal,
}

impl PensionParams {
    /// Build the set from a year's `tax_config` entries. Every catalogue key
    /// must be present; the error lists the ones that are not, in catalogue
    /// order. When a key has several rows the latest `valid_from` wins.
    pub fn resolve(entries: &[TaxConfigEntry]) -> Result<Self, Vec<String>> {
        let mut values: HashMap<&str, (&str, Decimal)> = HashMap::new();
        for e in entries.iter().filter(|e| e.kind == PENSION_KIND) {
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
            annual_allowance: get("pension_annual_allowance"),
            taper_threshold_income: get("pension_taper_threshold_income"),
            taper_threshold_adjusted: get("pension_taper_threshold_adjusted"),
            taper_rate: get("pension_taper_rate"),
            taper_minimum_allowance: get("pension_taper_minimum_allowance"),
            lump_sum_allowance: get("pension_lump_sum_allowance"),
        })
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
            kind: PENSION_KIND.to_string(),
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
    fn resolves_a_complete_set() {
        let params = PensionParams::resolve(&full_set()).expect("complete");
        assert_eq!(params.annual_allowance, d("1"));
        assert_eq!(params.taper_rate, d("1"));
        assert_eq!(params.lump_sum_allowance, d("1"));
    }

    #[test]
    fn names_every_missing_key() {
        let entries: Vec<_> = full_set()
            .into_iter()
            .filter(|e| e.rate_kind != "pension_lump_sum_allowance")
            .filter(|e| e.rate_kind != "pension_taper_rate")
            .collect();
        let missing = PensionParams::resolve(&entries).expect_err("incomplete");
        assert_eq!(
            missing,
            vec!["pension_taper_rate", "pension_lump_sum_allowance"]
        );
    }

    #[test]
    fn the_latest_valid_from_wins() {
        let mut entries = full_set();
        entries.push(entry("pension_annual_allowance", "9", "2025-10-01"));
        let params = PensionParams::resolve(&entries).expect("complete");
        assert_eq!(params.annual_allowance, d("9"));
    }

    #[test]
    fn ignores_rows_of_other_kinds() {
        let mut entries = full_set();
        entries.push(TaxConfigEntry {
            kind: "income".to_string(),
            rate_kind: "personal_allowance".to_string(),
            ..entry("pension_annual_allowance", "5", "2025-04-06")
        });
        assert!(PensionParams::resolve(&entries).is_ok());
    }
}
