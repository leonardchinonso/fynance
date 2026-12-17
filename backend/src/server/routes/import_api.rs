//! Import routes: POST /api/import (JSON), POST /api/import/csv,
//! POST /api/import/bulk (multipart).
//!
//! Auth notes:
//! - Loopback mode: requests pass without a token (browser UI can import).
//! - Non-loopback (Docker / remote): a valid bearer token is required.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Multipart, Query, State};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::IntoResponse;
use serde::Deserialize;

use crate::importers::llm_parser::StatementParser;
use crate::importers::provider::create_provider;
use crate::model::{
    BankFormat, ImportLog, ImportPayload, ImportResult, ImportTransaction,
    TransactionImportPreview, TransactionPreviewStatus,
};
use crate::server::auth::AuthContext;
use crate::server::error::AppError;
use crate::server::import_trace::ImportTrace;
use crate::server::state::AppState;
use crate::server::validation::validate_currency;

// ── Auth helper ───────────────────────────────────────────────────────────────

fn require_token_if_remote(state: &AppState, auth: &AuthContext) -> Result<(), AppError> {
    if !state.loopback_only && !matches!(auth, AuthContext::Token { .. }) {
        return Err(AppError::Unauthorized(
            "Bearer token required for import endpoints in non-loopback mode".to_string(),
        ));
    }
    Ok(())
}

// ── POST /api/import (legacy) ────────────────────────────────────────────────
//
// Wraps `import_json` and adds `Deprecation` / `Link` response headers
// pointing at the successor route `/api/transactions/import`. New callers
// should use the successor; this alias stays for backward compatibility.

pub async fn import_json_legacy(
    state: State<AppState>,
    auth: axum::extract::Extension<AuthContext>,
    q: Query<ImportJsonQuery>,
    payload: Json<ImportPayload>,
) -> axum::response::Response {
    let inner = import_json(state, auth, q, payload).await;
    let mut headers = HeaderMap::new();
    headers.insert("Deprecation", HeaderValue::from_static("true"));
    headers.insert(
        "Link",
        HeaderValue::from_static("</api/transactions/import>; rel=\"successor-version\""),
    );
    match inner {
        Ok(json) => (headers, json).into_response(),
        Err(err) => (headers, err.into_response()).into_response(),
    }
}

// ── POST /api/transactions/import ────────────────────────────────────────────

pub async fn import_json(
    State(state): State<AppState>,
    auth: axum::extract::Extension<AuthContext>,
    Query(q): Query<ImportJsonQuery>,
    Json(payload): Json<ImportPayload>,
) -> Result<Json<serde_json::Value>, AppError> {
    let mut trace = ImportTrace::new(
        "/api/transactions/import",
        &payload.account_id,
        payload.transactions.len(),
    );
    trace.dry_run = q.dry_run.unwrap_or(false);
    let result = import_json_inner(&state, &auth, &q, payload, &mut trace);
    trace.finish(&result);
    result
}

fn import_json_inner(
    state: &AppState,
    auth: &AuthContext,
    q: &ImportJsonQuery,
    payload: ImportPayload,
    trace: &mut ImportTrace,
) -> Result<Json<serde_json::Value>, AppError> {
    require_token_if_remote(state, auth)?;

    if payload.transactions.is_empty() {
        return Err(AppError::bad_request(
            "transactions array must not be empty",
            "empty_transactions",
        ));
    }

    let db = trace.lock(state);

    if !db.account_exists(&payload.account_id)? {
        return Err(AppError::bad_request(
            format!("account {} not found", payload.account_id),
            "account_not_found",
        ));
    }

    // Validate currencies for all transactions in the batch.
    for t in &payload.transactions {
        let currency = t.currency.as_deref().unwrap_or("GBP");
        validate_currency(&db, currency)?;
    }

    if q.dry_run.unwrap_or(false) {
        let preview_rows = db.dry_run_transactions(&payload.account_id, &payload.transactions)?;

        let rows_new = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::New)
            .count() as u64;
        let rows_duplicate = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Duplicate)
            .count() as u64;
        let rows_error = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Error)
            .count() as u64;

        let preview = TransactionImportPreview {
            account_id: payload.account_id.clone(),
            filename: "<api>".to_string(),
            detected_bank: BankFormat::Unknown,
            detection_confidence: 0.0,
            rows_total: payload.transactions.len() as u64,
            rows_new,
            rows_duplicate,
            rows_error,
            rows: preview_rows,
            payload,
        };

        return Ok(Json(serde_json::to_value(preview).unwrap()));
    }

    let result = trace.time_db(|| -> Result<ImportResult, AppError> {
        let result = db.insert_transactions_bulk(&payload.account_id, &payload.transactions)?;
        db.log_import(&ImportLog {
            filename: "<api>".to_string(),
            account_id: payload.account_id.clone(),
            rows_total: result.rows_total,
            rows_inserted: result.rows_inserted,
            rows_duplicate: result.rows_duplicate,
            source: "api".to_string(),
            detected_bank: BankFormat::Unknown,
            detection_confidence: 0.0,
        })?;
        Ok(result)
    })?;
    trace.inserted = result.rows_inserted;
    trace.duplicate = result.rows_duplicate;

    Ok(Json(serde_json::to_value(result).unwrap()))
}

// ── POST /api/import/csv ──────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CsvImportQuery {
    pub account: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ImportJsonQuery {
    #[serde(default)]
    pub dry_run: Option<bool>,
}

pub async fn import_csv(
    State(state): State<AppState>,
    auth: axum::extract::Extension<AuthContext>,
    Query(q): Query<CsvImportQuery>,
    multipart: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let mut trace = ImportTrace::new("/api/import/csv", q.account.as_deref().unwrap_or(""), 0);
    trace.dry_run = q.dry_run.unwrap_or(false);
    let result = import_csv_inner(&state, &auth, q, multipart, &mut trace).await;
    trace.finish(&result);
    result
}

async fn import_csv_inner(
    state: &AppState,
    auth: &AuthContext,
    q: CsvImportQuery,
    mut multipart: Multipart,
    trace: &mut ImportTrace,
) -> Result<Json<serde_json::Value>, AppError> {
    require_token_if_remote(state, auth)?;

    let account_id = q.account.ok_or_else(|| {
        AppError::bad_request("missing required parameter: account", "account_not_found")
    })?;

    {
        let db = trace.lock(state);
        if !db.account_exists(&account_id)? {
            return Err(AppError::bad_request(
                format!("account {account_id} not found"),
                "account_not_found",
            ));
        }
    }

    let (filename, raw_csv) = extract_csv_from_multipart(&mut multipart).await?;

    let parser = crate::importers::llm_parser::LlmStatementParser::new(create_provider()?);
    let min_detection_confidence = parser.min_detection_confidence;
    let min_row_confidence = parser.min_row_confidence;

    let (parsed, _call) = parser.parse(&raw_csv, &filename, None, None).await?;

    if parsed.detection_confidence < min_detection_confidence {
        return Err(AppError::bad_request(
            format!(
                "LLM detection confidence {:.2} is below threshold {min_detection_confidence:.2}",
                parsed.detection_confidence
            ),
            "invalid_csv",
        ));
    }

    trace.rows_in = parsed.rows.len() as u64;

    if q.dry_run.unwrap_or(false) {
        let db = trace.lock(state);
        let preview_rows =
            db.dry_run_transactions_from_parsed(&account_id, &parsed.rows, min_row_confidence)?;

        let import_transactions: Vec<ImportTransaction> = parsed
            .rows
            .iter()
            .filter(|r| r.row_confidence >= min_row_confidence)
            .map(|r| ImportTransaction {
                date: r.date,
                description: r
                    .merchant
                    .as_deref()
                    .filter(|m: &&str| !m.is_empty())
                    .unwrap_or(&r.description)
                    .to_string(),
                amount: r.amount,
                currency: Some(r.currency.clone()),
                category_id: r.category_id.clone(),
                category_source: r
                    .category_id
                    .as_ref()
                    .map(|_| crate::model::CategorySource::Rule),
                notes: r.notes.clone(),
                is_recurring: None,
                exclude_from_summary: None,
                source_document_ids: Vec::new(),
            })
            .collect();

        let rows_new = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::New)
            .count() as u64;
        let rows_duplicate = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Duplicate)
            .count() as u64;
        let rows_error = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Error)
            .count() as u64;

        let preview = TransactionImportPreview {
            account_id: account_id.clone(),
            filename,
            detected_bank: parsed.detected_bank,
            detection_confidence: parsed.detection_confidence,
            rows_total: parsed.rows.len() as u64,
            rows_new,
            rows_duplicate,
            rows_error,
            rows: preview_rows,
            payload: ImportPayload {
                account_id,
                transactions: import_transactions,
            },
        };

        return Ok(Json(serde_json::to_value(preview).unwrap()));
    }

    let result = {
        let db = trace.lock(state);
        let result = trace.time_db(|| {
            process_parsed_statement(&db, &account_id, &filename, parsed, min_row_confidence)
        })?;
        trace.inserted = result.rows_inserted;
        trace.duplicate = result.rows_duplicate;
        result
    };

    {
        let db = trace.lock(state);
        trace.time_db(|| {
            db.log_import(&ImportLog {
                filename: filename.clone(),
                account_id: account_id.to_string(),
                rows_total: result.rows_total,
                rows_inserted: result.rows_inserted,
                rows_duplicate: result.rows_duplicate,
                source: "csv_api".to_string(),
                detected_bank: result.detected_bank,
                detection_confidence: result.detection_confidence,
            })
        })?;
    }

    Ok(Json(serde_json::to_value(result).unwrap()))
}

// ── POST /api/import/bulk ─────────────────────────────────────────────────────

pub async fn import_bulk(
    State(state): State<AppState>,
    auth: axum::extract::Extension<AuthContext>,
    mut multipart: Multipart,
) -> Result<Json<Vec<ImportResult>>, AppError> {
    require_token_if_remote(&state, &auth)?;

    // Collect all files and accounts from the multipart form.
    // Expected fields: `files[]` (file upload) and `accounts[]` (account ID text),
    // paired in order.
    let mut files: Vec<(String, String, String)> = Vec::new(); // (account_id, filename, raw_csv)

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(e.to_string(), "invalid_csv"))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "files[]" || field_name == "file" {
            let filename = field.file_name().unwrap_or("upload.csv").to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::bad_request(e.to_string(), "invalid_csv"))?;
            let raw_csv = String::from_utf8(bytes.to_vec())
                .map_err(|_| AppError::bad_request("CSV file is not valid UTF-8", "invalid_csv"))?;
            files.push(("__pending__".to_string(), filename, raw_csv));
        } else if field_name == "accounts[]" || field_name == "account" {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::bad_request(e.to_string(), "invalid_csv"))?;
            let account_id = String::from_utf8(bytes.to_vec()).map_err(|_| {
                AppError::bad_request("invalid account_id encoding", "account_not_found")
            })?;
            if let Some(last) = files.last_mut() {
                if last.0 == "__pending__" {
                    last.0 = account_id;
                }
            }
        }
    }

    if files.is_empty() {
        return Err(AppError::bad_request("no files provided", "missing_file"));
    }

    let parser = crate::importers::llm_parser::LlmStatementParser::new(create_provider()?);
    let min_detection_confidence = parser.min_detection_confidence;
    let min_row_confidence = parser.min_row_confidence;
    let parser: Arc<dyn StatementParser> = Arc::new(parser);

    let mut results = Vec::new();

    for (account_id, filename, raw_csv) in files {
        if account_id == "__pending__" {
            results.push(ImportResult {
                filename: filename.clone(),
                errors: vec![crate::model::ImportRowError {
                    index: 0,
                    reason: "no account_id provided for this file".to_string(),
                }],
                ..ImportResult::default()
            });
            continue;
        }

        let account_exists = {
            let db = state.db();
            db.account_exists(&account_id)?
        };
        if !account_exists {
            results.push(ImportResult {
                filename: filename.clone(),
                account_id: account_id.clone(),
                errors: vec![crate::model::ImportRowError {
                    index: 0,
                    reason: format!("account {account_id} not found"),
                }],
                ..ImportResult::default()
            });
            continue;
        }

        let parse_result = parser.parse(&raw_csv, &filename, None, None).await;

        match parse_result {
            Err(e) => {
                results.push(ImportResult {
                    filename: filename.clone(),
                    account_id: account_id.clone(),
                    errors: vec![crate::model::ImportRowError {
                        index: 0,
                        reason: e.to_string(),
                    }],
                    ..ImportResult::default()
                });
            }
            Ok((parsed, _call)) => {
                if parsed.detection_confidence < min_detection_confidence {
                    results.push(ImportResult {
                        filename: filename.clone(),
                        account_id: account_id.clone(),
                        errors: vec![crate::model::ImportRowError {
                            index: 0,
                            reason: format!(
                                "detection confidence too low: {:.2}",
                                parsed.detection_confidence
                            ),
                        }],
                        ..ImportResult::default()
                    });
                    continue;
                }

                let mut trace =
                    ImportTrace::new("/api/import/bulk", &account_id, parsed.rows.len());
                let result = {
                    let db = trace.lock(&state);
                    let processed = trace.time_db(|| {
                        process_parsed_statement(
                            &db,
                            &account_id,
                            &filename,
                            parsed,
                            min_row_confidence,
                        )
                    });
                    match processed {
                        Ok(r) => {
                            trace.inserted = r.rows_inserted;
                            trace.duplicate = r.rows_duplicate;
                            trace.finish(&Ok::<(), AppError>(()));
                            r
                        }
                        Err(e) => {
                            let message = e.to_string();
                            trace.finish(&Err::<(), _>(AppError::Internal(e)));
                            ImportResult {
                                filename: filename.clone(),
                                account_id: account_id.clone(),
                                errors: vec![crate::model::ImportRowError {
                                    index: 0,
                                    reason: message,
                                }],
                                ..ImportResult::default()
                            }
                        }
                    }
                };

                {
                    let db = state.db();
                    let _ = db.log_import(&ImportLog {
                        filename: filename.clone(),
                        account_id: account_id.clone(),
                        rows_total: result.rows_total,
                        rows_inserted: result.rows_inserted,
                        rows_duplicate: result.rows_duplicate,
                        source: "csv_api_bulk".to_string(),
                        detected_bank: result.detected_bank,
                        detection_confidence: result.detection_confidence,
                    });
                }

                results.push(result);
            }
        }
    }

    Ok(Json(results))
}

// ── Shared helpers ────────────────────────────────────────────────────────────

async fn extract_csv_from_multipart(
    multipart: &mut Multipart,
) -> Result<(String, String), AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::bad_request(e.to_string(), "invalid_csv"))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" || name == "files[]" {
            let filename = field.file_name().unwrap_or("upload.csv").to_string();
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::bad_request(e.to_string(), "invalid_csv"))?;
            if bytes.is_empty() {
                return Err(AppError::bad_request(
                    "uploaded file is empty",
                    "missing_file",
                ));
            }
            let raw = String::from_utf8(bytes.to_vec())
                .map_err(|_| AppError::bad_request("CSV file is not valid UTF-8", "invalid_csv"))?;
            return Ok((filename, raw));
        }
    }
    Err(AppError::bad_request(
        "no file field found in multipart body",
        "missing_file",
    ))
}

fn process_parsed_statement(
    db: &crate::storage::Db,
    account_id: &str,
    filename: &str,
    parsed: crate::importers::llm_parser::ParsedStatement,
    min_row_confidence: f32,
) -> anyhow::Result<ImportResult> {
    use crate::model::{InsertOutcome, Transaction};

    let mut result = ImportResult {
        filename: filename.to_string(),
        account_id: account_id.to_string(),
        detected_bank: parsed.detected_bank,
        detection_confidence: parsed.detection_confidence,
        ..ImportResult::default()
    };

    let mut occurrences = crate::util::dedupe::Occurrences::default();
    for (i, mut row) in parsed.rows.into_iter().enumerate() {
        result.rows_total += 1;
        if row.row_confidence < min_row_confidence {
            tracing::warn!(
                filename,
                row_confidence = row.row_confidence,
                threshold = min_row_confidence,
                "skipping low-confidence row"
            );
            continue;
        }
        crate::importers::unified::resolve_row_category_id(db, &mut row)?;
        let tx = Transaction::from_unified(row, account_id, &mut occurrences, i);
        match db.insert_transaction(&tx)? {
            InsertOutcome::Inserted => result.rows_inserted += 1,
            InsertOutcome::Duplicate => result.rows_duplicate += 1,
        }
    }

    Ok(result)
}
