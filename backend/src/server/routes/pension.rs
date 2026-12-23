//! Pension report routes (plan 33).
//!
//! `GET /api/pension/report?profile_id=` is the whole report: the tapered
//! allowance position per tax year with carry-forward, what is free to
//! contribute now, excluded transfer-ins and the pot. `PUT /api/pension/inputs`
//! stores one profile's pension income overrides for a tax year, the fallback
//! the taper uses when the liability computation fails for that year.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;

use crate::pension::gather;
use crate::pension::types::{PensionInputs, PensionReport, PutPensionInputsPayload};
use crate::server::error::AppError;
use crate::server::routes::tax::validate_tax_year;
use crate::server::state::AppState;
use crate::server::validation::validate_profile_id;
use crate::util::fx::FxRateMap;

#[derive(Debug, Deserialize)]
pub struct PensionQuery {
    pub profile_id: Option<String>,
}

// ── GET /api/pension/report ───────────────────────────────────────────────────

pub async fn get_pension_report(
    State(state): State<AppState>,
    Query(q): Query<PensionQuery>,
) -> Result<Json<PensionReport>, AppError> {
    let profile_id = q
        .profile_id
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request("profile_id is required", "missing_profile_id"))?;

    // One lock for the whole request: the liability engine reuses this guard.
    let db = state.db();
    if !db.profile_exists(&profile_id)? {
        return Err(AppError::bad_request(
            format!("profile {profile_id} not found"),
            "profile_not_found",
        ));
    }
    let fx = FxRateMap::new(db.get_currencies()?)?;
    let historical = db.get_exchange_rates_for_quote(fx.preferred())?;
    let fx = fx.with_historical(historical);

    Ok(Json(gather::build_report(&db, &profile_id, &fx)?))
}

// ── PUT /api/pension/inputs ───────────────────────────────────────────────────

pub async fn put_pension_inputs(
    State(state): State<AppState>,
    Json(body): Json<PutPensionInputsPayload>,
) -> Result<Json<PensionInputs>, AppError> {
    validate_profile_id(&body.profile_id)?;
    validate_tax_year(&body.tax_year)?;
    if let Some(v) = body.adjusted_income {
        require_non_negative(v, "adjusted_income")?;
    }
    if let Some(v) = body.threshold_income {
        require_non_negative(v, "threshold_income")?;
    }

    let db = state.db();
    if !db.profile_exists(&body.profile_id)? {
        return Err(AppError::bad_request(
            format!("profile {} not found", body.profile_id),
            "profile_not_found",
        ));
    }

    // The body replaces the stored row: a field that is absent or null is
    // stored as NULL (no override), so sending both figures keeps both and
    // sending one null clears it.
    db.put_pension_inputs(&PensionInputs {
        profile_id: body.profile_id.clone(),
        tax_year: body.tax_year.clone(),
        adjusted_income: body.adjusted_income,
        threshold_income: body.threshold_income,
        updated_at: None,
    })?;
    let stored = db
        .get_pension_inputs(&body.profile_id, &body.tax_year)?
        .ok_or_else(|| {
            AppError::Internal(anyhow::anyhow!("pension inputs row vanished after write"))
        })?;
    Ok(Json(stored))
}

fn require_non_negative(v: rust_decimal::Decimal, field: &str) -> Result<(), AppError> {
    if v < rust_decimal::Decimal::ZERO {
        return Err(AppError::bad_request(
            format!("{field} must not be negative"),
            "negative_amount",
        ));
    }
    Ok(())
}
