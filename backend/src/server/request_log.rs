//! One INFO line per HTTP request: `req route= method= status= ms= bytes_in=`.
//!
//! The route is the matched path pattern (`/api/accounts/:id`), so ids and
//! months never reach the log. Query strings and bodies are never read.
//!
//! Two layers cooperate. [`record_route`] sits on the inner `/api` router,
//! where axum knows the full matched pattern, and copies it onto the response.
//! [`log_request`] sits outermost, so it also sees auth rejections, static
//! files and panics, and reads the pattern back from the response.

use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::http::header::CONTENT_LENGTH;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::Response;

/// The matched route pattern, carried from the inner router to [`log_request`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedRoute(pub String);

const UNMATCHED_API: &str = "unmatched_api";
const STATIC_FILES: &str = "static";
const HEALTH_ROUTE: &str = "/api/health";

pub async fn record_route(req: Request, next: Next) -> Response {
    let matched = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| MatchedRoute(p.as_str().to_string()));
    let mut response = next.run(req).await;
    if let Some(matched) = matched {
        response.extensions_mut().insert(matched);
    }
    response
}

pub async fn log_request(req: Request, next: Next) -> Response {
    let started = Instant::now();
    let is_api = req.uri().path().starts_with("/api/");
    let method = req.method().clone();
    let bytes_in = content_length(req.headers());

    let response = next.run(req).await;

    let matched = response
        .extensions()
        .get::<MatchedRoute>()
        .map(|m| m.0.as_str());
    let route = route_label(matched, is_api);
    let status = response.status();
    let ms = started.elapsed().as_millis() as u64;

    if is_quiet(route, status) {
        tracing::debug!(route, method = %method, status = status.as_u16(), ms, bytes_in, "req");
    } else {
        tracing::info!(route, method = %method, status = status.as_u16(), ms, bytes_in, "req");
    }
    response
}

/// Route pattern for the log, with stand-ins when no pattern matched.
fn route_label(matched: Option<&str>, is_api: bool) -> &str {
    match (matched, is_api) {
        (Some(pattern), _) => pattern,
        (None, true) => UNMATCHED_API,
        (None, false) => STATIC_FILES,
    }
}

/// Health checks and successful static-file fetches would drown the log.
fn is_quiet(route: &str, status: StatusCode) -> bool {
    route == HEALTH_ROUTE || (route == STATIC_FILES && status.is_success())
}

fn content_length(headers: &HeaderMap) -> u64 {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use axum::middleware::from_fn;
    use axum::routing::get;
    use tower::ServiceExt;

    use super::*;

    #[test]
    fn route_label_prefers_the_matched_pattern() {
        assert_eq!(
            route_label(Some("/api/accounts/:id"), true),
            "/api/accounts/:id"
        );
        assert_eq!(route_label(None, true), "unmatched_api");
        assert_eq!(route_label(None, false), "static");
    }

    #[test]
    fn only_health_and_static_successes_are_quiet() {
        assert!(is_quiet("/api/health", StatusCode::OK));
        assert!(is_quiet("static", StatusCode::OK));
        assert!(!is_quiet("static", StatusCode::NOT_FOUND));
        assert!(!is_quiet("/api/parse", StatusCode::OK));
    }

    #[test]
    fn content_length_defaults_to_zero() {
        let mut headers = HeaderMap::new();
        assert_eq!(content_length(&headers), 0);
        headers.insert(CONTENT_LENGTH, "1234".parse().unwrap());
        assert_eq!(content_length(&headers), 1234);
        headers.insert(CONTENT_LENGTH, "not-a-number".parse().unwrap());
        assert_eq!(content_length(&headers), 0);
    }

    #[tokio::test]
    async fn nested_route_pattern_reaches_the_outer_layer() {
        let api = Router::new()
            .route("/items/:id", get(|| async { "ok" }))
            .layer(from_fn(record_route));
        let app = Router::new().nest("/api", api).layer(from_fn(log_request));

        let response = app
            .oneshot(
                HttpRequest::builder()
                    .uri("/api/items/42?secret=1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.extensions().get::<MatchedRoute>(),
            Some(&MatchedRoute("/api/items/:id".to_string()))
        );
    }
}
