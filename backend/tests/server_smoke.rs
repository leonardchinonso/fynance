//! Smoke tests for the Phase 2 Axum router: build the app against a
//! tempfile DB and drive it in-process with `tower::ServiceExt::oneshot`
//! so we exercise middleware + handlers without binding a socket.

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use fynance::server::build_router;
use fynance::storage::Db;
use tempfile::tempdir;
use tower::ServiceExt;

fn test_router() -> (axum::Router, Arc<Mutex<Db>>) {
    let dir = tempdir().unwrap();
    // Leak the tempdir so it outlives the test process -- the path is
    // /tmp-ish and OS cleanup will handle it.
    let path = dir.keep().join("server_smoke.db");
    let db = Db::open(&path).unwrap();
    let shared = Arc::new(Mutex::new(db));
    (build_router(shared.clone(), true), shared)
}

fn request(method: Method, uri: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

fn request_json(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

#[tokio::test]
async fn health_endpoint_responds_without_auth() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request(Method::GET, "/api/health"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn openapi_docs_endpoint_embeds_categories() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request(Method::GET, "/api/docs"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let spec: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(spec["openapi"], "3.1.0");
    assert!(spec["x-fynance"]["categories"].is_object());
    assert!(spec["paths"]["/api/transactions"].is_object());
}

#[tokio::test]
async fn unknown_path_falls_back_to_embedded_index_html() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request(Method::GET, "/some/spa/route"))
        .await
        .unwrap();
    if response.status() != StatusCode::OK
        && fynance::server::static_files::embedded_frontend_is_empty()
    {
        panic!(
            "this binary was compiled with an empty frontend/dist, so no frontend is embedded \
             and every unknown path 404s instead of falling back to index.html.\n\n\
             `include_dir!` embeds frontend/dist at COMPILE time and does not track its \
             contents as a build dependency, so running `npm run build` now will NOT fix this \
             on its own -- cargo has no reason to recompile a source file that didn't change.\n\n\
             Fix: `cd frontend && npm run build`, then force a recompile with \
             `touch backend/src/server/static_files.rs` before re-running this test. \
             See backend/RUNNING.md > Troubleshooting."
        );
    }
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(content_type.starts_with("text/html"));
}

#[tokio::test]
async fn fresh_db_has_no_default_profile() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request(Method::GET, "/api/profiles"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let profiles: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        profiles.as_array().map(|a| a.len()),
        Some(0),
        "a fresh database must not auto-seed a default profile"
    );
}

fn new_account_body(profile_ids: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "id": "acc1",
        "name": "Current",
        "institution": "TestBank",
        "type": "checking",
        "profile_ids": profile_ids,
    })
}

#[tokio::test]
async fn create_account_requires_a_profile() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request_json(
            Method::POST,
            "/api/accounts",
            new_account_body(serde_json::json!([])),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn create_account_rejects_unknown_profile() {
    let (app, _) = test_router();
    let response = app
        .oneshot(request_json(
            Method::POST,
            "/api/accounts",
            new_account_body(serde_json::json!(["ghost"])),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn create_account_succeeds_with_existing_profile() {
    let (app, db) = test_router();
    {
        let db = db.lock().unwrap();
        db.create_profile("alice", "Alice").unwrap();
    }
    let response = app
        .oneshot(request_json(
            Method::POST,
            "/api/accounts",
            new_account_body(serde_json::json!(["alice"])),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let account: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(account["profile_ids"], serde_json::json!(["alice"]));
}

#[tokio::test]
async fn token_lifecycle_create_validate_revoke() {
    let (_app, db) = test_router();
    let raw = {
        let db = db.lock().unwrap();
        db.create_token("smoke").unwrap()
    };
    assert!(raw.starts_with("fyn_"));

    {
        let db = db.lock().unwrap();
        let name = db.validate_token(&raw).unwrap();
        assert_eq!(name.as_deref(), Some("smoke"));
    }

    {
        let db = db.lock().unwrap();
        db.revoke_token("smoke").unwrap();
        let after = db.validate_token(&raw).unwrap();
        assert!(after.is_none());
    }
}

/// A second `POST /api/investments` with the same key as a stored event (the
/// time of day aside) is refused with the stored event's id, whatever its
/// time, and stores nothing. Genuine repeats go through the import route.
#[tokio::test]
async fn second_same_key_investment_post_is_409_whatever_the_time() {
    let (app, db) = test_router();
    {
        let db = db.lock().unwrap();
        db.create_profile("alice", "Alice").unwrap();
    }
    let account = serde_json::json!({
        "id": "isa",
        "name": "ISA",
        "institution": "TestBroker",
        "type": "investment",
        "profile_ids": ["alice"],
    });
    let response = app
        .clone()
        .oneshot(request_json(Method::POST, "/api/accounts", account))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let event_at = |time: &str| {
        serde_json::json!({
            "account_id": "isa",
            "event_type": "vest",
            "symbol": "ACME",
            "date": format!("2026-03-15T{time}"),
            "quantity": "10",
            "price_per_share": "25.00",
            "currency": "GBP",
            "source_document_ids": [],
        })
    };
    let post = |body: serde_json::Value| {
        let app = app.clone();
        async move {
            let response = app
                .oneshot(request_json(Method::POST, "/api/investments", body))
                .await
                .unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            (status, body)
        }
    };

    let (status, first) = post(event_at("12:00:00")).await;
    assert_eq!(status, StatusCode::OK);
    for time in ["12:00:00", "15:30:00"] {
        let (status, refused) = post(event_at(time)).await;
        assert_eq!(status, StatusCode::CONFLICT, "posted at {time}: {refused}");
        assert_eq!(refused["code"], "investment_exists");
        assert_eq!(refused["existing_id"], first["id"]);
    }

    let response = app
        .oneshot(request(Method::GET, "/api/investments?account_id=isa"))
        .await
        .unwrap();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let events: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(events.as_array().map(|a| a.len()), Some(1));
}

/// `GET /api/transactions` filters on `accounts`; a caller that sends
/// `account_id` (what the rest of the API calls it) must get that account's
/// rows only, not every account's.
#[tokio::test]
async fn transactions_list_filters_by_account_id_alias() {
    let (app, db) = test_router();
    {
        let db = db.lock().unwrap();
        db.create_profile("alice", "Alice").unwrap();
    }
    for id in ["acc-a", "acc-b"] {
        let response = app
            .clone()
            .oneshot(request_json(
                Method::POST,
                "/api/accounts",
                serde_json::json!({
                    "id": id,
                    "name": id,
                    "institution": "TestBank",
                    "type": "checking",
                    "profile_ids": ["alice"],
                }),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = app
            .clone()
            .oneshot(request_json(
                Method::POST,
                "/api/transactions/import",
                serde_json::json!({
                    "account_id": id,
                    "transactions": [{
                        "date": "2026-03-01T00:00:00",
                        "description": format!("Shop {id}"),
                        "amount": "-5.00",
                        "currency": "GBP",
                    }],
                }),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    let count = |uri: &'static str| {
        let app = app.clone();
        async move {
            let response = app.oneshot(request(Method::GET, uri)).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let page: serde_json::Value = serde_json::from_slice(&body).unwrap();
            page["total"].as_u64().unwrap()
        }
    };
    assert_eq!(count("/api/transactions").await, 2);
    assert_eq!(count("/api/transactions?accounts=acc-a").await, 1);
    assert_eq!(count("/api/transactions?account_id=acc-a").await, 1);
    assert_eq!(count("/api/transactions?account=acc-b").await, 1);
}
