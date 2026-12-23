//! UK tax liability for one profile and tax year (plan 32): income tax, Class 4
//! NIC and CGT, less tax already paid. `compute` is pure; `gather` reads the
//! database.

pub mod compute;
pub mod gather;
pub mod params;
pub mod types;

use crate::storage::db::Db;
use crate::util::fx::FxRateMap;

#[derive(Debug)]
pub enum LiabilityError {
    /// `tax_config` has no row for these `income` parameter keys.
    ConfigIncomplete(Vec<String>),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for LiabilityError {
    fn from(e: anyhow::Error) -> Self {
        Self::Other(e)
    }
}

/// The whole bill for one profile and tax year.
pub fn compute_tax_liability(
    db: &Db,
    profile_id: &str,
    tax_year: &str,
    fx: &FxRateMap,
) -> Result<types::TaxLiability, LiabilityError> {
    let (gathered, params) = gather::gather(db, profile_id, tax_year, fx)?;
    Ok(compute::assemble(gathered, &params))
}
