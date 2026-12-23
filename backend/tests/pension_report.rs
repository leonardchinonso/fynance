//! `GET /api/pension/report` and `PUT /api/pension/inputs` (plan 33). The
//! arithmetic itself is unit-tested in `pension::compute`; these tests pin the
//! wiring: the year window, the transfer exclusion, the carry-forward sums,
//! the pot, the income-source fallback chain and the seeded parameters. All
//! data synthetic.
//!
//! The report is "now"-based, so every assertion is derived from the
//! response's `current_tax_year` and the seeded config rather than from a
//! hardcoded year, and the tests pass whatever day they run on.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::{Datelike, NaiveDate, Utc};
use fynance::model::{Account, AccountType};
use fynance::server::build_router;
use fynance::storage::Db;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tower::ServiceExt;

fn test_router() -> (axum::Router, Arc<Mutex<Db>>) {
    let dir = tempdir().unwrap();
    let path = dir.keep().join("pension_report_test.db");
    let db = Db::open(&path).unwrap();
    db.create_profile("alex", "Alex").unwrap();
    let shared = Arc::new(Mutex::new(db));
    (build_router(shared.clone(), true), shared)
}

async fn call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(match body {
            Some(b) => Body::from(b.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

fn assert_dec(actual: &Value, expected: &str) {
    let actual = Decimal::from_str(actual.as_str().unwrap_or_default())
        .unwrap_or_else(|_| panic!("expected a decimal string, got {actual}"));
    assert_eq!(
        actual,
        Decimal::from_str(expected).unwrap(),
        "value {actual}"
    );
}

/// The tax year containing `date`, as its start year (April for 6 April).
fn start_year_of(date: NaiveDate) -> i32 {
    if date.month() >= 4 {
        date.year()
    } else {
        date.year() - 1
    }
}

fn year_label(start_year: i32) -> String {
    format!("{start_year}-{:02}", (start_year + 1) % 100)
}

#[tokio::test]
async fn rejects_missing_profile_unknown_profile_bad_years_and_negative_amounts() {
    let (app, _db) = test_router();

    let (status, body) = call(&app, Method::GET, "/api/pension/report", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "missing_profile_id");

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/pension/report?profile_id=nobody",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "profile_not_found");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/pension/inputs",
        Some(json!({ "profile_id": "alex", "tax_year": "2026-28" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_tax_year");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/pension/inputs",
        Some(json!({ "profile_id": "nobody", "tax_year": "2026-27" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "profile_not_found");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/pension/inputs",
        Some(json!({
            "profile_id": "alex", "tax_year": "2026-27", "adjusted_income": "-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "negative_amount");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/pension/inputs",
        Some(json!({
            "profile_id": "alex", "tax_year": "2026-27", "threshold_income": "-0.01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "negative_amount");
}

#[tokio::test]
async fn the_report_windows_the_years_excludes_transfers_and_sums_the_carry_forward() {
    let (app, db_shared) = test_router();
    let today = Utc::now().date_naive();
    let sy = start_year_of(today);
    let as_of = today - chrono::Duration::days(1);
    let today_str = today.format("%Y-%m-%d").to_string();

    {
        let db = db_shared.lock().unwrap();
        db.create_account(&Account {
            id: "pension1".to_string(),
            name: "Synthetic Pension".to_string(),
            institution: "TestBank".to_string(),
            account_type: AccountType::Pension,
            currency: "GBP".to_string(),
            balance: None,
            balance_date: None,
            is_active: true,
            notes: None,
            profile_ids: vec!["alex".to_string()],
            is_stale: None,
            is_available: true,
        })
        .unwrap();
    }

    // The pot: one cash holding valued yesterday, so `as_of` is exact
    // whatever day the test runs.
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/holdings/pension1",
        Some(json!([
            {
                "symbol": "SYNTHCASH",
                "name": "Synthetic cash",
                "holding_type": "cash",
                "currency": "GBP",
                "as_of": as_of.format("%Y-%m-%dT00:00:00").to_string(),
                "value": "150000"
            }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Whether the current year's income tax parameters are seeded decides
    // whether the liability computes and the payslip's employee line shows.
    let (status, cfg) = call(
        &app,
        Method::GET,
        &format!("/api/tax-config?tax_year={}", year_label(sy)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cfg}");
    let has_income_params = cfg["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "income");

    // A payslip for the current year when its income parameters are seeded:
    // its employee pension line must split the input but never be added to
    // it (plan 33 D3, the double-counting guard). Dated today, so the period
    // is inside the current tax year and never in the future, whatever day
    // the test runs on.
    if has_income_params {
        let (status, source) = call(
            &app,
            Method::POST,
            "/api/income-sources",
            Some(
                json!({ "profile_id": "alex", "source_type": "employment", "name": "Employer A" }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{source}");
        let (status, rec) = call(
            &app,
            Method::POST,
            "/api/income-records",
            Some(json!({
                "source_id": source["id"],
                "period_start": today_str.clone(),
                "period_end": today_str.clone(),
                "pay_date": today_str,
                "line_items": [
                    { "line_type": "taxable_pay", "amount": "100000" },
                    { "line_type": "employee_pension", "amount": "12000" }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{rec}");
    }

    // Three inflows on the pension account: this year's contribution, dated
    // today so it is always in the past and always listed in the current
    // year's months; last year's contribution and the transfer-in two years
    // back, both on June 15, which is inside every tax year it is dated in.
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/transactions/import",
        Some(json!({
            "account_id": "pension1",
            "transactions": [
                { "date": format!("{today_str}T00:00:00"), "description": "Synthetic employer contribution", "amount": "24000", "currency": "GBP" },
                { "date": format!("{}-06-15", sy - 1), "description": "Synthetic contribution", "amount": "10000", "currency": "GBP" },
                { "date": format!("{}-06-15", sy - 2), "description": "Synthetic transfer", "amount": "36000", "currency": "GBP", "notes": "TRANSFER-IN from old scheme" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rows_inserted"], 3, "{body}");

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/pension/report?profile_id=alex",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The report's clock and the test's must agree: a midnight crossing
    // between them would move every date this test wrote.
    assert_eq!(body["current_tax_year"].as_str().unwrap(), year_label(sy));

    // The year window: current first, then the three before, newest first.
    let years = body["years"].as_array().unwrap();
    assert_eq!(years.len(), 4);
    for (i, y) in years.iter().enumerate() {
        assert_eq!(y["tax_year"].as_str().unwrap(), year_label(sy - i as i32));
    }

    // Input: this year's contribution counts; the noted transfer-in two
    // years back is excluded and listed.
    assert_eq!(years[0]["input"]["total"], "24000");
    assert_eq!(years[1]["input"]["total"], "10000");
    assert_eq!(years[2]["input"]["total"], "0");
    let excluded = body["excluded_transfers"]["rows"].as_array().unwrap();
    assert_eq!(excluded.len(), 1);
    assert_eq!(
        excluded[0]["date"].as_str().unwrap(),
        format!("{}-06-15", sy - 2)
    );
    assert_eq!(excluded[0]["amount"], "36000");
    assert_eq!(excluded[0]["note"], "TRANSFER-IN from old scheme");
    assert_eq!(body["excluded_transfers"]["total"], "36000");

    // The employee split: the payslip's line appears, and the input total is
    // still only the money that reached the account.
    if has_income_params {
        // Threshold income is the liability's taxable pay itself: net-pay
        // taxable pay already excludes the employee contribution, so it is
        // not deducted again (the s228ZA(4) figure, plan 33 D4).
        assert_eq!(years[0]["taper"]["income_source"], "liability");
        assert_eq!(years[0]["taper"]["threshold_income"], "100000");
        assert_eq!(years[0]["taper"]["adjusted_income"], "124000");
        assert_eq!(years[0]["input"]["employee"], "12000");
        assert_eq!(years[0]["input"]["employer"], "12000");
    } else {
        assert!(years[0]["input"]["employee"].is_null());
    }

    // The current year's months run from the start of the tax year to this
    // month, zero filled, so the contribution (dated today) is listed.
    let months = years[0]["input"]["months"].as_array().unwrap();
    assert!(!months.is_empty());
    assert_eq!(months[0]["month"].as_str().unwrap(), format!("{sy}-04"));
    assert!(
        months.iter().any(|m| m["amount"] == "24000"),
        "the contribution month is listed: {months:?}"
    );

    // Carry-forward: the current year's available carry-forward is the sum of
    // the three previous years' unused, nulls contributing nothing; the
    // source lists are the three years before each displayed year.
    let cf: Decimal = years[1..]
        .iter()
        .map(|y| {
            y["unused"]
                .as_str()
                .and_then(|s| Decimal::from_str(s).ok())
                .unwrap_or_default()
        })
        .sum();
    assert_dec(&years[0]["carry_forward_available"], &cf.to_string());
    assert_dec(&body["available_now"]["carry_forward"], &cf.to_string());
    let cf0 = years[0]["carry_forward_from"].as_array().unwrap();
    assert_eq!(cf0.len(), 3);
    assert_eq!(cf0[0]["tax_year"].as_str().unwrap(), year_label(sy - 3));
    assert_eq!(cf0[1]["tax_year"].as_str().unwrap(), year_label(sy - 2));
    assert_eq!(cf0[2]["tax_year"].as_str().unwrap(), year_label(sy - 1));

    match years[0]["unused"].as_str() {
        Some(s) => assert_dec(&body["available_now"]["this_year_unused"], s),
        None => assert!(body["available_now"]["this_year_unused"].is_null()),
    }
    match years[0]["tapered_allowance"]
        .as_str()
        .and_then(|s| Decimal::from_str(s).ok())
    {
        Some(tapered) => {
            let total = (tapered + cf - Decimal::from_str("24000").unwrap()).max(Decimal::ZERO);
            assert_dec(&body["available_now"]["total"], &total.to_string());
        }
        None => assert!(body["available_now"]["total"].is_null()),
    }

    // The pot: the holding's value, as of yesterday.
    let pot = &body["pot"];
    assert!(!pot.is_null());
    assert_dec(&pot["value"], "150000");
    assert_eq!(
        pot["as_of"].as_str().unwrap(),
        as_of.format("%Y-%m-%d").to_string()
    );
    let accounts = pot["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_dec(&accounts[0]["value"], "150000");
    assert_eq!(accounts[0]["currency"], "GBP");
}

#[tokio::test]
async fn every_seeded_year_carries_every_pension_key() {
    let (app, _db) = test_router();
    // The seed table (db/sql/schema.sql) covers these years. Each must carry
    // one entry per catalogue key; the figures are the statutory ones the
    // crew checked against GOV.UK (rates-and-allowances-pension-schemes,
    // PTM051100, PTM057100 and s228ZA), recorded in the seed comments.
    let seeded: [(&str, &str, &str, &str, &str, &str); 5] = [
        // year, allowance, threshold income, adjusted income, minimum, LSA
        ("2022-23", "40000", "200000", "240000", "4000", "268275"),
        ("2023-24", "60000", "200000", "260000", "10000", "268275"),
        ("2024-25", "60000", "200000", "260000", "10000", "268275"),
        ("2025-26", "60000", "200000", "260000", "10000", "268275"),
        ("2026-27", "60000", "200000", "260000", "10000", "268275"),
    ];
    for (year, allowance, ti, ai, minimum, lsa) in seeded {
        let (status, body) = call(
            &app,
            Method::GET,
            &format!("/api/tax-config?tax_year={year}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let pension: BTreeMap<&str, &Value> = body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "pension")
            .map(|e| (e["rate_kind"].as_str().unwrap(), e))
            .collect();
        for (key, expected) in [
            ("pension_annual_allowance", allowance),
            ("pension_taper_threshold_income", ti),
            ("pension_taper_threshold_adjusted", ai),
            ("pension_taper_minimum_allowance", minimum),
            ("pension_lump_sum_allowance", lsa),
        ] {
            let e = pension
                .get(key)
                .unwrap_or_else(|| panic!("{year} is missing {key}"));
            assert_dec(&e["amount"], expected);
        }
        let rate = pension
            .get("pension_taper_rate")
            .unwrap_or_else(|| panic!("{year} is missing pension_taper_rate"));
        assert_dec(&rate["rate"], "0.5");
    }
}

#[tokio::test]
async fn the_not_assessed_year_is_warned_about_and_the_override_replaces_it() {
    let (app, _db) = test_router();
    let (status, body) = call(
        &app,
        Method::GET,
        "/api/pension/report?profile_id=alex",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The current year: always displayed, and with no income records the
    // profile has, the year the override must reach.
    let year = body["current_tax_year"].as_str().unwrap().to_string();

    let (status, cfg) = call(
        &app,
        Method::GET,
        &format!("/api/tax-config?tax_year={year}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cfg}");
    let has_pension_params = cfg["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "pension");
    if !has_pension_params {
        // The seed range has moved past the current year: nulls and a
        // warning, never a failure.
        assert!(body["years"][0]["allowance"].is_null());
        assert!(
            body["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w.as_str().unwrap().contains("pension parameters")),
            "{body:?}"
        );
        return;
    }

    // The liability computes but carries no pay or profit item (or the year's
    // income parameters are missing), so the year is not assessed with the
    // reason named, never a silent zero taper.
    let not_assessed = format!("income for {year} was not assessed");
    let warning = body["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w.as_str().unwrap().contains(&not_assessed))
        .unwrap_or_else(|| panic!("the not-assessed warning names {year}: {body:?}"))
        .as_str()
        .unwrap()
        .to_string();
    let has_income_params = cfg["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "income");
    if has_income_params {
        assert!(warning.contains("no income recorded"), "{warning}");
    }

    // Not assessed: the standard allowance is shown and nothing was
    // contributed, so the unused is the full allowance.
    let aa = cfg["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "pension" && e["rate_kind"] == "pension_annual_allowance")
        .unwrap()
        .clone();
    let unused_before = body["years"][0]["unused"].as_str().unwrap();
    assert_dec(
        &Value::String(unused_before.to_string()),
        aa["amount"].as_str().unwrap(),
    );

    // The override: both figures, stored and echoed back.
    let (status, put) = call(
        &app,
        Method::PUT,
        "/api/pension/inputs",
        Some(json!({
            "profile_id": "alex",
            "tax_year": year,
            "adjusted_income": "270000",
            "threshold_income": "205000"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{put}");
    assert_eq!(put["profile_id"], "alex");
    assert_eq!(put["tax_year"], year.as_str());
    assert_eq!(put["adjusted_income"], "270000");
    assert_eq!(put["threshold_income"], "205000");
    assert!(put["updated_at"].as_str().is_some());

    let (status, after) = call(
        &app,
        Method::GET,
        "/api/pension/report?profile_id=alex",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let still_warned = after["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().contains(&not_assessed));
    assert!(!still_warned, "the override removed the warning: {after:?}");
    assert_eq!(after["years"][0]["taper"]["income_source"], "user");

    // The taper now works from the overrides: reduction is the rate times
    // the adjusted-income excess, floored, off the standard allowance and
    // never below the minimum.
    let value_of = |rate_kind: &str, use_rate: bool| -> Decimal {
        let e = cfg["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "pension" && e["rate_kind"] == rate_kind)
            .unwrap_or_else(|| panic!("{year} is missing {rate_kind}"))
            .clone();
        Decimal::from_str(
            e[if use_rate { "rate" } else { "amount" }]
                .as_str()
                .unwrap(),
        )
        .unwrap()
    };
    let allowance = value_of("pension_annual_allowance", false);
    let rate = value_of("pension_taper_rate", true);
    let ti_threshold = value_of("pension_taper_threshold_income", false);
    let ai_threshold = value_of("pension_taper_threshold_adjusted", false);
    let minimum = value_of("pension_taper_minimum_allowance", false);
    let override_ti = Decimal::from_str("205000").unwrap();
    let override_ai = Decimal::from_str("270000").unwrap();
    let applies = override_ti > ti_threshold && override_ai > ai_threshold;
    let reduction = if applies {
        (rate * (override_ai - ai_threshold)).floor()
    } else {
        Decimal::ZERO
    };
    let tapered = (allowance - reduction).max(minimum);

    let unused_after = after["years"][0]["unused"].as_str().unwrap();
    assert_dec(
        &Value::String(unused_after.to_string()),
        &tapered.to_string(),
    );
}
