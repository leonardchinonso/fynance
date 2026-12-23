//! `GET /api/tax/liability/:tax_year` (plan 32) and the income-tax parameters
//! it reads from `tax_config`. The arithmetic itself is unit-tested in
//! `liability::compute`; these tests pin the wiring. All data synthetic.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::NaiveDateTime;
use fynance::model::{
    Account, AccountType, CategoryType, CreateCategoryPayload, ImportTransaction,
};
use fynance::server::build_router;
use fynance::storage::Db;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tower::ServiceExt;

fn test_router() -> (axum::Router, Arc<Mutex<Db>>) {
    let dir = tempdir().unwrap();
    let path = dir.keep().join("tax_liability_test.db");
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

fn leaf(db: &Db, parent: &str, name: &str, ty: CategoryType) -> fynance::model::Category {
    let p = db
        .create_category(&CreateCategoryPayload {
            name: parent.to_string(),
            parent_id: None,
            display_order: None,
            description: None,
            category_type: ty,
        })
        .unwrap();
    db.create_category(&CreateCategoryPayload {
        name: name.to_string(),
        parent_id: Some(p.id.clone()),
        display_order: None,
        description: None,
        category_type: ty,
    })
    .unwrap()
}

fn txn(date: &str, amount: &str, category_id: &str) -> ImportTransaction {
    ImportTransaction {
        date: NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S").unwrap(),
        description: "Synthetic".to_string(),
        amount: Decimal::from_str(amount).unwrap(),
        currency: Some("GBP".to_string()),
        category_id: Some(category_id.to_string()),
        category_source: None,
        notes: None,
        is_recurring: None,
        exclude_from_summary: None,
        source_document_ids: Vec::new(),
    }
}

async fn liability(app: &axum::Router, year: &str) -> (StatusCode, Value) {
    call(
        app,
        Method::GET,
        &format!("/api/tax/liability/{year}?profile_id=alex"),
        None,
    )
    .await
}

#[tokio::test]
async fn rejects_a_missing_profile_a_bad_year_and_an_unknown_profile() {
    let (app, _db) = test_router();

    let (status, body) = call(&app, Method::GET, "/api/tax/liability/2025-26", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "missing_profile_id");

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/tax/liability/2025-27?profile_id=alex",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_tax_year");

    let (status, body) = call(
        &app,
        Method::GET,
        "/api/tax/liability/2025-26?profile_id=nobody",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "profile_not_found");
}

#[tokio::test]
async fn computes_the_bill_from_payslips_interest_and_dividends() {
    let (app, db_shared) = test_router();
    {
        let db = db_shared.lock().unwrap();
        db.create_account(&Account {
            id: "solo".to_string(),
            name: "Solo Savings".to_string(),
            institution: "TestBank".to_string(),
            account_type: AccountType::Savings,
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
        let interest = leaf(&db, "Xt Int", "Xt Interest", CategoryType::InterestTaxable);
        let dividends = leaf(&db, "Xt Div", "Xt Dividends", CategoryType::DividendTaxable);
        db.insert_transactions_bulk(
            "solo",
            &[
                txn("2025-06-01T10:00:00", "800", &interest.id),
                txn("2025-06-02T10:00:00", "700", &dividends.id),
            ],
        )
        .unwrap();
    }

    let (status, body) = call(
        &app,
        Method::POST,
        "/api/income-sources",
        Some(json!({ "profile_id": "alex", "source_type": "employment", "name": "Employer A" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let source_id = body["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::POST,
        "/api/income-records",
        Some(json!({
            "source_id": source_id,
            "period_start": "2025-06-01",
            "period_end": "2025-06-30",
            "pay_date": "2025-06-27",
            "line_items": [
                { "line_type": "taxable_pay", "amount": "30000" },
                { "line_type": "paye_tax", "amount": "3000" },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, body) = liability(&app, "2025-26").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["tax_year"], "2025-26");
    assert_dec(&body["totals"]["non_savings"], "30000");
    assert_dec(&body["totals"]["savings"], "800");
    assert_dec(&body["totals"]["dividends"], "700");
    assert_dec(&body["taxable"]["non_savings"], "17430");
    // 17,430 at 20%, interest inside the savings allowance, dividends past the
    // 500 allowance at the ordinary rate.
    assert_dec(&body["income_tax"], "3503.50");
    assert_dec(&body["total_paid"], "3000");
    assert_dec(&body["balance"], "503.50");
    assert_eq!(body["outcome"], "due");
    assert_eq!(body["balance_due_by"], "2027-01-31");
    assert_eq!(body["cgt"]["status"], "none");
    assert!(body["class4"].is_null());
    let items = body["items"].as_array().unwrap();
    assert!(
        items.iter().any(|i| i["key"] == format!("pay:{source_id}")
            && i["treatment"] == "non_savings"
            && i["amount"] == "30000"),
        "the taxable pay item is listed: {items:?}"
    );
    assert!(
        body["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == "personal_allowance" && p["amount"] == "12570")
    );
    assert!(!body["steps"].as_array().unwrap().is_empty());

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-inputs/alex/2025-26",
        Some(json!({ "tax_deducted_at_source": "100" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_dec(&body["tax_deducted_at_source"], "100");

    let (_, body) = liability(&app, "2025-26").await;
    assert_dec(&body["total_paid"], "3100");
    assert_dec(&body["balance"], "403.50");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-inputs/alex/2025-26",
        Some(json!({ "payments_on_account_paid": "-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "negative_amount");
}

#[tokio::test]
async fn earlier_years_underpaid_in_code_is_optional_and_reduces_the_paye_credited() {
    let (app, _db) = test_router();
    let (status, source) = call(
        &app,
        Method::POST,
        "/api/income-sources",
        Some(json!({ "profile_id": "alex", "source_type": "employment", "name": "Employer A" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{source}");
    let (status, rec) = call(
        &app,
        Method::POST,
        "/api/income-records",
        Some(json!({
            "source_id": source["id"],
            "period_start": "2025-06-01",
            "period_end": "2025-06-30",
            "pay_date": "2025-06-27",
            "line_items": [
                { "line_type": "taxable_pay", "amount": "30000" },
                { "line_type": "paye_tax", "amount": "3000" },
            ],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{rec}");

    let (_, before) = liability(&app, "2025-26").await;
    assert_dec(&before["income_tax"], "3486.00");
    assert_dec(&before["balance"], "486.00");
    assert_dec(&before["total_paid"], "3000");

    let (status, body) = call(&app, Method::GET, "/api/tax-inputs/alex/2025-26", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_dec(&body["earlier_years_underpaid_in_code"], "0");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-inputs/alex/2025-26",
        Some(json!({ "earlier_years_underpaid_in_code": "400" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_dec(&body["earlier_years_underpaid_in_code"], "400");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-inputs/alex/2025-26",
        Some(json!({ "tax_deducted_at_source": "50" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_dec(&body["tax_deducted_at_source"], "50");
    assert_dec(&body["earlier_years_underpaid_in_code"], "400");

    let (_, after) = liability(&app, "2025-26").await;
    assert_dec(&after["total_paid"], "2650");
    assert_dec(&after["balance"], "836.00");
    let line = after["tax_paid"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["key"] == "earlier_years_underpaid_in_code")
        .expect("the earlier years line");
    assert_dec(&line["amount"], "-400");
    assert!(
        after["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["key"] == "paid:earlier_years_underpaid_in_code")
    );

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-inputs/alex/2025-26",
        Some(json!({ "earlier_years_underpaid_in_code": "-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "negative_amount");
}

#[tokio::test]
async fn the_trading_allowance_is_one_per_person_across_businesses() {
    let (app, _db) = test_router();
    for name in ["Business A", "Business B"] {
        let (status, source) = call(
            &app,
            Method::POST,
            "/api/income-sources",
            Some(json!({ "profile_id": "alex", "source_type": "self_employment", "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{source}");
        let (status, rec) = call(
            &app,
            Method::POST,
            "/api/income-records",
            Some(json!({
                "source_id": source["id"],
                "period_start": "2025-06-01",
                "period_end": "2025-06-30",
                "line_items": [
                    { "line_type": "sales", "amount": "3000" },
                    { "line_type": "platform_fees", "amount": "200" },
                ],
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{rec}");
    }

    let (status, body) = liability(&app, "2025-26").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_dec(&body["totals"]["non_savings"], "5000");
    assert_dec(&body["class4"]["profits"], "5000");
    assert!(
        body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["key"] == "trading_allowance")
    );
}

#[tokio::test]
async fn a_year_without_income_parameters_is_refused() {
    let (app, _db) = test_router();
    let (status, body) = liability(&app, "2031-32").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "tax_config_incomplete");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("personal_allowance")
    );
}

#[tokio::test]
async fn putting_one_family_leaves_the_other_alone() {
    let (app, _db) = test_router();
    let count = |body: &Value, kind: &str| {
        body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == kind)
            .count()
    };
    let (_, before) = call(&app, Method::GET, "/api/tax-config?tax_year=2025-26", None).await;
    let income_before = count(&before, "income");
    assert!(income_before > 0);

    let (status, _) = call(
        &app,
        Method::PUT,
        "/api/tax-config",
        Some(json!({
            "tax_year": "2025-26",
            "entries": [{
                "kind": "aea", "valid_from": "2025-04-06", "valid_to": "2026-04-05",
                "amount": "3000"
            }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, after) = call(&app, Method::GET, "/api/tax-config?tax_year=2025-26", None).await;
    assert_eq!(count(&after, "income"), income_before);
    assert_eq!(count(&after, "rate"), 0, "the CGT family was replaced");

    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-config",
        Some(json!({
            "tax_year": "2025-26",
            "entries": [{
                "kind": "income", "rate_kind": "personal_allowance",
                "valid_from": "2025-04-06", "valid_to": "2026-04-05", "amount": "9000"
            }],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["code"], "tax_config_incomplete");
    assert!(body["error"].as_str().unwrap().contains("basic_rate_limit"));
    let (_, after) = call(&app, Method::GET, "/api/tax-config?tax_year=2025-26", None).await;
    assert_eq!(
        count(&after, "income"),
        income_before,
        "a refused PUT writes nothing"
    );

    let full_set: Vec<Value> = after["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "income")
        .map(|e| {
            let amount = if e["rate_kind"] == "personal_allowance" {
                json!("9000")
            } else {
                e["amount"].clone()
            };
            json!({
                "kind": "income", "rate_kind": e["rate_kind"],
                "valid_from": e["valid_from"], "valid_to": e["valid_to"],
                "amount": amount, "rate": e["rate"],
            })
        })
        .collect();
    let (status, body) = call(
        &app,
        Method::PUT,
        "/api/tax-config",
        Some(json!({ "tax_year": "2025-26", "entries": full_set })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, after) = call(&app, Method::GET, "/api/tax-config?tax_year=2025-26", None).await;
    assert_eq!(count(&after, "income"), income_before);
    assert_eq!(count(&after, "aea"), 1, "the CGT family was left alone");
}

#[tokio::test]
async fn income_parameters_are_validated() {
    let (app, _db) = test_router();
    let put = |entry: Value| {
        call(
            &app,
            Method::PUT,
            "/api/tax-config",
            Some(json!({ "tax_year": "2025-26", "entries": [entry] })),
        )
    };
    let (status, body) = put(json!({
        "kind": "income", "rate_kind": "no_such_key",
        "valid_from": "2025-04-06", "valid_to": "2026-04-05", "amount": "1"
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_income_parameter");

    let (status, body) = put(json!({
        "kind": "income", "rate_kind": "basic_rate",
        "valid_from": "2025-04-06", "valid_to": "2026-04-05", "amount": "0.2"
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "missing_income_value");

    let (status, body) = put(json!({
        "kind": "income", "rate_kind": "basic_rate",
        "valid_from": "2025-04-06", "valid_to": "2026-04-05", "rate": "20"
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "income_value_out_of_range");
}
