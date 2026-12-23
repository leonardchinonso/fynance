//! Pension annual allowance report (plan 33): the tapered allowance position
//! per tax year with carry-forward, month-by-month usage, excluded transfer-ins
//! and the pot. `compute` holds the pure arithmetic; `gather` reads the
//! database and the liability engine.

pub mod compute;
pub mod gather;
pub mod params;
pub mod types;
