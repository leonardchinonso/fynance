//! Document parser pipeline for the 2-stage import redesign.
//! Orchestrates: preprocess -> classify -> extract -> deduplicate.
//!
//! Phase 2: Multi-file CSV support with cross-document relationship detection.

use std::sync::Arc;

use anyhow::{Result, anyhow};
use chrono::Local;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;
use ts_rs::TS;

use crate::importers::llm_parser::StatementParser;
use crate::importers::parse_guards;
use crate::importers::pdf_parser::{
    PdfHoldingsParser, PdfInvestmentsParser, PdfPeriodicHoldingsParser, PdfStatementParser,
};
use crate::importers::provider::{LlmProvider, ProgressTx};
use crate::importers::unified::UnifiedStatementRow;
use crate::model::{
    Agent, AuthSource, BankFormat, CategorySource, CreateInvestmentEventBody, Holding, HoldingType,
    HoldingsImportPayload, HoldingsIngestionResult, ImportPayload, ImportTransaction,
    IngestionMetadata, IngestionPreview, IngestionStatus, InvestmentIngestionResult,
    InvestmentsImportPayload, KnownHolding, TransactionIngestionResult, TransactionPreviewStatus,
};
use crate::storage::Db;

use super::holdings_parser::{
    HoldingsExtractor, LlmHoldingsParser, ParsedHoldingRow, ParsedHoldings,
};
use super::investments_parser::{LlmInvestmentsParser, ParsedInvestmentRow};
use super::periodic_holdings_parser::LlmPeriodicHoldingsParser;

// ── Public types ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileFormat {
    Csv,
    Pdf,
    Excel,
    /// PNG/JPEG/GIF/WEBP screenshot of a statement; sent to the LLM as an image
    /// content block (same extraction path as PDF).
    Image,
}

#[derive(Debug, Clone)]
pub struct DocumentInput {
    pub filename: String,
    pub format: FileFormat,
    pub text_content: String,
    pub raw_bytes: Vec<u8>,
    pub original_size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    Transactions,
    Holdings,
    Investments,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "lowercase")]
pub enum ParseMode {
    Split,
    #[default]
    Unified,
}

/// **EXPERIMENTAL — testing only, not for production use.** Opt-in knobs for
/// trying alternative parsing strategies and model agents. The web UI never
/// sends this; omitting it runs the default unified pipeline. Kept on the API
/// surface so split mode and specific model agents can be exercised by tests
/// and ad-hoc scripts.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ExperimentalParseOptions {
    #[serde(default)]
    pub mode: ParseMode,
    /// Override every LLM call's model. `None` uses per-parser defaults.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    /// Which Anthropic credential to use. `None` defaults to
    /// [`AuthSource::Auto`], which prefers the Claude subscription OAuth token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthSource>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ParseHints {
    pub return_type: ReturnType,
    /// **EXPERIMENTAL — testing only.** Omit for the default unified pipeline.
    /// See [`ExperimentalParseOptions`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub experimental: Option<ExperimentalParseOptions>,
    /// Free-text hint surfaced to every parser's prompt verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl ParseHints {
    pub fn mode(&self) -> ParseMode {
        self.experimental.map(|e| e.mode).unwrap_or_default()
    }

    pub fn agent(&self) -> Option<Agent> {
        self.experimental.and_then(|e| e.agent)
    }

    pub fn auth(&self) -> AuthSource {
        self.experimental.and_then(|e| e.auth).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct ReturnType {
    #[serde(default)]
    pub transactions: bool,
    #[serde(default)]
    pub holdings: HoldingsReturnConfig,
    #[serde(default)]
    pub investments: bool,
    /// Payslips and P60s. Exclusive: cannot be combined with another kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tax_documents: Option<bool>,
}

impl ReturnType {
    pub fn is_valid(&self) -> bool {
        self.transactions || self.holdings.enabled || self.investments || self.wants_tax_documents()
    }

    pub fn wants_tax_documents(&self) -> bool {
        self.tax_documents.unwrap_or(false)
    }

    /// Whether a statement kind (transactions, holdings or investments) is also requested.
    pub fn wants_statement_data(&self) -> bool {
        self.transactions || self.holdings.enabled || self.investments
    }

    pub fn to_content_types(&self) -> Vec<ContentType> {
        let mut types = Vec::new();
        if self.transactions {
            types.push(ContentType::Transactions);
        }
        if self.holdings.enabled {
            types.push(ContentType::Holdings);
        }
        if self.investments {
            types.push(ContentType::Investments);
        }
        if types.is_empty() {
            types.push(ContentType::Unknown);
        }
        types
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
pub struct HoldingsReturnConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<SnapshotPeriod>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export, export_to = "../../frontend/src/bindings/")]
#[serde(rename_all = "snake_case")]
pub enum SnapshotPeriod {
    Monthly,
    Quarterly,
    Yearly,
}

#[derive(Debug, Clone)]
pub struct ExtractionResult {
    pub transactions: Vec<UnifiedStatementRow>,
    pub holdings: Vec<Holding>,
    pub investments: Vec<ParsedInvestmentRow>,
    pub detected_bank: BankFormat,
    pub detection_confidence: f32,
    pub calls: Vec<crate::model::ParserCallCost>,
}

#[derive(Debug)]
pub enum PipelineOutcome {
    Success { extraction: ExtractionResult },
    NeedsClarification(Box<IngestionPreview>),
}

// ── Public API ──────────────────────────────────────────────────────────────

/// Run the multi-file LLM pipeline: derive content type from hints, extract each, merge.
/// Does NOT touch the database. Classification is skipped since return_type tells us
/// what to extract and institution is derived from the account DB lookup.
pub async fn run_multi_file_pipeline(
    documents: &[DocumentInput],
    hints: &ParseHints,
    _account_institution: &str,
    provider: Arc<dyn LlmProvider>,
    progress_tx: Option<ProgressTx>,
) -> Result<PipelineOutcome> {
    let content_types = hints.return_type.to_content_types();
    let extraction =
        extract_all_parallel(documents, &content_types, hints, provider, progress_tx).await?;
    Ok(PipelineOutcome::Success { extraction })
}

/// Run deduplication checks and assemble the final IngestionPreview.
/// Requires DB access. Called synchronously after the LLM pipeline completes.
#[allow(clippy::too_many_arguments)]
pub fn build_multi_preview(
    extraction: ExtractionResult,
    account_id: &str,
    account_institution: &str,
    num_files: usize,
    db: &Db,
    processing_time_ms: u64,
    doc_ids_by_filename: &std::collections::HashMap<String, String>,
    all_doc_ids: &[String],
) -> Result<IngestionPreview> {
    let min_row_confidence: f32 = std::env::var("FYNANCE_IMPORT_MIN_ROW_CONF")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.70);

    let institution_detected = Some(account_institution.to_string());
    let detection_confidence = extraction.detection_confidence;
    let estimated_price = crate::importers::pricing::estimated_price(extraction.calls.clone());
    let mut notes: Vec<String> = vec![];
    // Counts rows that could not be attributed to a single source document and
    // fell back to all of the call's documents. Surfaced as a note below.
    let attribution_fallbacks = std::cell::Cell::new(0usize);

    // ── Transaction deduplication ────────────────────────────────────────────

    let tx_result = if !extraction.transactions.is_empty() {
        // Resolve each row's source documents once; reused for the preview rows
        // and the (filtered) commit payload so attribution stays consistent.
        let tx_source_ids: Vec<Vec<String>> = extraction
            .transactions
            .iter()
            .map(|r| {
                resolve_source_ids(
                    r.source_file.as_deref(),
                    doc_ids_by_filename,
                    all_doc_ids,
                    &attribution_fallbacks,
                )
            })
            .collect();

        let mut preview_rows = db.dry_run_transactions_from_parsed(
            account_id,
            &extraction.transactions,
            min_row_confidence,
        )?;
        for (row, ids) in preview_rows.iter_mut().zip(tx_source_ids.iter()) {
            row.source_document_ids = ids.clone();
        }

        // API contract is id-only: resolve legacy name-only categories
        // (Monzo CSV) to ids; ImportTransaction.category stays None.
        //
        // The payload holds every non-error preview row, duplicates included,
        // in preview order. Commit numbers same-key rows across the whole
        // payload, so a duplicate must be sent for the rows after it to keep
        // the occurrence numbers the preview showed; the web UI maps preview
        // rows to payload indices by this rule (`payload_index.ts`).
        let import_transactions: Vec<ImportTransaction> = extraction
            .transactions
            .iter()
            .zip(&preview_rows)
            .enumerate()
            .filter(|(_, (_, p))| p.status != TransactionPreviewStatus::Error)
            .map(|(i, (r, _))| {
                let (category_id, category_source) = if let Some(ref id) = r.category_id {
                    (Some(id.clone()), Some(CategorySource::Agent))
                } else if let Some(ref name) = r.category {
                    match db.resolve_category_by_name(name).ok().flatten() {
                        Some(cat) if cat.parent_id.is_some() => {
                            (Some(cat.id), Some(CategorySource::Rule))
                        }
                        _ => (None, None),
                    }
                } else {
                    (None, None)
                };
                ImportTransaction {
                    date: r.date,
                    description: r
                        .merchant
                        .as_deref()
                        .filter(|m| !m.is_empty())
                        .unwrap_or(&r.description)
                        .to_string(),
                    amount: r.amount,
                    currency: Some(r.currency.clone()),
                    category_id,
                    category_source,
                    notes: r.notes.clone(),
                    is_recurring: None,
                    exclude_from_summary: None,
                    source_document_ids: tx_source_ids[i].clone(),
                }
            })
            .collect();

        let rows_new = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::New)
            .count();
        let rows_dup = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Duplicate)
            .count();
        let rows_err = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Error)
            .count();

        TransactionIngestionResult {
            count: preview_rows.len(),
            new: rows_new,
            duplicate: rows_dup,
            errors: rows_err,
            rows: preview_rows,
            payload: Some(ImportPayload {
                account_id: account_id.to_string(),
                transactions: import_transactions,
            }),
        }
    } else {
        TransactionIngestionResult {
            count: 0,
            new: 0,
            duplicate: 0,
            errors: 0,
            rows: vec![],
            payload: None,
        }
    };

    // ── Holdings deduplication ───────────────────────────────────────────────

    let known_holdings = load_known_holdings(db, account_id);

    let holdings_result = if !extraction.holdings.is_empty() {
        let mut holdings_with_account: Vec<Holding> = extraction
            .holdings
            .into_iter()
            .map(|mut h| {
                h.account_id = account_id.to_string();
                h.source_document_ids = resolve_source_ids(
                    h.source_file.as_deref(),
                    doc_ids_by_filename,
                    all_doc_ids,
                    &attribution_fallbacks,
                );
                h
            })
            .collect();

        let unreconciled = parse_guards::unreconciled_derived_balances(
            &holdings_with_account,
            &extraction.transactions,
            &db.balance_anchors(account_id).unwrap_or_default(),
        );
        if !unreconciled.is_empty() {
            let dropped: std::collections::HashSet<usize> =
                unreconciled.iter().map(|(i, _)| *i).collect();
            notes.extend(unreconciled.into_iter().map(|(_, note)| note));
            let mut index = 0;
            holdings_with_account.retain(|_| {
                index += 1;
                !dropped.contains(&(index - 1))
            });
        }

        let mut previews = db.dry_run_holdings(account_id, &holdings_with_account)?;
        let mut kept_stored = 0;
        for (p, h) in previews.iter_mut().zip(holdings_with_account.iter()) {
            p.source_document_ids = h.source_document_ids.clone();
            // A computed figure never overwrites a stored one: it would turn a
            // correct snapshot into a guess.
            if p.derived && p.status == "modify" {
                p.status = "duplicate".to_string();
                kept_stored += 1;
            }
        }
        if kept_stored > 0 {
            notes.push(format!(
                "kept the stored value on {kept_stored} snapshot(s) where the parse only computed a different one (see existing_value on each row)"
            ));
        }

        let rows_new = previews.iter().filter(|p| p.status == "new").count();
        let rows_modify = previews.iter().filter(|p| p.status == "modify").count();

        // Commit only the actionable rows; unchanged snapshots ("duplicate") are
        // skipped, mirroring transactions. Order matches `previews`, so the
        // frontend's row->payload index mapping (new/modify only) still aligns.
        let payload_holdings: Vec<Holding> = holdings_with_account
            .iter()
            .zip(previews.iter())
            .filter(|(_, p)| p.status != "duplicate")
            .map(|(h, _)| h.clone())
            .collect();

        HoldingsIngestionResult {
            count: previews.len(),
            new: rows_new,
            modify: rows_modify,
            rows: previews,
            payload: Some(HoldingsImportPayload {
                account_id: account_id.to_string(),
                holdings: payload_holdings,
            }),
            known_holdings,
        }
    } else {
        HoldingsIngestionResult {
            count: 0,
            new: 0,
            modify: 0,
            rows: vec![],
            payload: None,
            known_holdings,
        }
    };

    // ── Investment deduplication ─────────────────────────────────────────────

    let investments_result = if !extraction.investments.is_empty() {
        let inv_source_ids: Vec<Vec<String>> = extraction
            .investments
            .iter()
            .map(|r| {
                resolve_source_ids(
                    r.source_file.as_deref(),
                    doc_ids_by_filename,
                    all_doc_ids,
                    &attribution_fallbacks,
                )
            })
            .collect();

        let mut preview_rows =
            db.dry_run_investments(account_id, &extraction.investments, min_row_confidence)?;
        for (row, ids) in preview_rows.iter_mut().zip(inv_source_ids.iter()) {
            row.source_document_ids = ids.clone();
        }

        let rows_new = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::New)
            .count();
        let rows_dup = preview_rows
            .iter()
            .filter(|r| r.status == TransactionPreviewStatus::Duplicate)
            .count();

        // Every non-error preview row, duplicates included, in preview order,
        // as for transactions above. A row the preview could not read (an
        // unknown type, a bad date or number) stays out like a low-confidence
        // one: commit would only reject it, and keeping it would shift the
        // payload index of every row after it.
        let payload_events: Vec<CreateInvestmentEventBody> = extraction
            .investments
            .iter()
            .zip(&preview_rows)
            .enumerate()
            .filter(|(_, (_, p))| p.status != TransactionPreviewStatus::Error)
            .map(|(i, (r, _))| CreateInvestmentEventBody {
                account_id: account_id.to_string(),
                event_type: r.event_type.clone(),
                symbol: r.symbol.clone(),
                date: r.date.clone(),
                quantity: r.quantity.clone(),
                price_per_share: r.price_per_share.clone(),
                fee: parse_guards::payload_fee(&r.event_type, &r.fee),
                currency: r.currency.clone(),
                fee_currency: parse_guards::payload_fee(&r.event_type, &r.fee)
                    .and(r.fee_currency.clone()),
                notes: r.notes.clone(),
                source_document_ids: inv_source_ids[i].clone(),
            })
            .collect();

        InvestmentIngestionResult {
            count: preview_rows.len(),
            new: rows_new,
            duplicate: rows_dup,
            rows: preview_rows,
            payload: Some(InvestmentsImportPayload {
                account_id: account_id.to_string(),
                events: payload_events,
            }),
        }
    } else {
        InvestmentIngestionResult {
            count: 0,
            new: 0,
            duplicate: 0,
            rows: vec![],
            payload: None,
        }
    };

    // ── Assemble ────────────────────────────────────────────────────────────

    if investments_result.count > 0
        && investments_result
            .rows
            .iter()
            .all(|r| r.status == TransactionPreviewStatus::Error)
    {
        notes.push(format!(
            "all {} investment rows failed validation, so nothing would be imported (first reason: {})",
            investments_result.count,
            investments_result.rows[0].error_reason.as_deref().unwrap_or("unknown")
        ));
    }
    if tx_result.count > 0 && tx_result.errors == tx_result.count {
        notes.push(format!(
            "all {} transaction rows failed validation, so nothing would be imported",
            tx_result.count
        ));
    }

    let fallbacks = attribution_fallbacks.get();
    if fallbacks > 0 {
        notes.push(format!(
            "{fallbacks} row(s) could not be matched to a single source file and were \
             linked to all {} uploaded documents.",
            all_doc_ids.len()
        ));
    }

    Ok(IngestionPreview {
        status: IngestionStatus::Success,
        metadata: IngestionMetadata {
            files_processed: num_files,
            institution_detected,
            detection_confidence,
            processing_time_ms,
            notes,
            relationships_found: vec![],
            estimated_price,
        },
        transactions: tx_result,
        holdings: holdings_result,
        investments: investments_result,
        clarifications_needed: vec![],
        documents: vec![],
        tax_documents: None,
    })
}

/// Resolve a row's `source_file` to the document id(s) it should be linked to.
///
/// - No documents in the call: empty (manual/no-document path).
/// - Exactly one document: that document (the filename is unambiguous).
/// - `source_file` matches an uploaded filename: just that document.
/// - Otherwise (missing or unmatched, with multiple documents): fall back to
///   all of the call's documents and bump `fallbacks` so a note can be shown.
fn resolve_source_ids(
    source_file: Option<&str>,
    by_filename: &std::collections::HashMap<String, String>,
    all_ids: &[String],
    fallbacks: &std::cell::Cell<usize>,
) -> Vec<String> {
    if all_ids.is_empty() {
        return Vec::new();
    }
    if all_ids.len() == 1 {
        return all_ids.to_vec();
    }
    if let Some(file) = source_file {
        if let Some(id) = by_filename.get(file) {
            return vec![id.clone()];
        }
    }
    fallbacks.set(fallbacks.get() + 1);
    all_ids.to_vec()
}

// ── Parallel extraction ─────────────────────────────────────────────────────

async fn extract_all_parallel(
    documents: &[DocumentInput],
    content_types: &[ContentType],
    hints: &ParseHints,
    provider: Arc<dyn LlmProvider>,
    progress_tx: Option<ProgressTx>,
) -> Result<ExtractionResult> {
    let mut join_set: JoinSet<(String, ContentType, Result<ExtractionResult>)> = JoinSet::new();

    let user_hint = hints.hint.clone();
    let period = hints.return_type.holdings.period.clone();
    let agent_override = hints.agent();

    let active_content_types: Vec<&ContentType> = content_types
        .iter()
        .filter(|ct| **ct != ContentType::Unknown)
        .collect();
    let total_tasks = documents.len() * active_content_types.len();
    tracing::info!(
        documents = documents.len(),
        content_types = ?active_content_types,
        period = ?period,
        total_tasks,
        "parse: starting extraction across {} documents x {} content types ({} LLM calls)",
        documents.len(),
        active_content_types.len(),
        total_tasks,
    );

    for doc in documents {
        for ct in content_types {
            if *ct == ContentType::Unknown {
                continue;
            }

            let filename = doc.filename.clone();
            let doc_clone = doc.clone();
            let ct_clone = ct.clone();
            let hint_clone = user_hint.clone();
            let period_clone = period.clone();
            let provider_clone = provider.clone();

            let task_id = format!("{}:{:?}", doc.filename, ct).to_lowercase();
            let task_provider = match &progress_tx {
                Some(tx) => provider_clone
                    .with_progress(tx.clone(), Some(task_id))
                    .unwrap_or(provider_clone),
                None => provider_clone,
            };

            join_set.spawn(async move {
                let res = extract_single_file(
                    &doc_clone,
                    &ct_clone,
                    hint_clone.as_deref(),
                    period_clone.as_ref(),
                    task_provider,
                    agent_override,
                )
                .await;
                (filename, ct_clone, res)
            });
        }
    }

    let mut merged = ExtractionResult {
        transactions: vec![],
        holdings: vec![],
        investments: vec![],
        detected_bank: BankFormat::Unknown,
        detection_confidence: 0.0,
        calls: vec![],
    };

    let mut max_confidence: f32 = 0.0;
    let mut completed: usize = 0;

    while let Some(joined) = join_set.join_next().await {
        let (filename, ct, res) = joined.map_err(|e| anyhow!("extraction task panicked: {e}"))?;
        match res {
            Ok(mut extraction) => {
                completed += 1;
                tracing::info!(
                    filename = %filename,
                    content_type = ?ct,
                    transactions = extraction.transactions.len(),
                    holdings = extraction.holdings.len(),
                    investments = extraction.investments.len(),
                    detection_confidence = extraction.detection_confidence,
                    "parse: extraction OK"
                );
                // Split mode extracts per file, so attribution is exact: every
                // row from this task came from `filename`.
                for t in &mut extraction.transactions {
                    t.source_file = Some(filename.clone());
                }
                for h in &mut extraction.holdings {
                    h.source_file = Some(filename.clone());
                }
                for inv in &mut extraction.investments {
                    inv.source_file = Some(filename.clone());
                }
                merged.transactions.extend(extraction.transactions);
                merged.holdings.extend(extraction.holdings);
                merged.investments.extend(extraction.investments);
                merged.calls.extend(extraction.calls);
                if extraction.detection_confidence > max_confidence {
                    max_confidence = extraction.detection_confidence;
                    merged.detected_bank = extraction.detected_bank;
                }
            }
            Err(e) => {
                tracing::error!(
                    filename = %filename,
                    content_type = ?ct,
                    error = %e,
                    "parse: extraction FAILED"
                );
                return Err(anyhow!(
                    "extraction failed for `{filename}` ({:?}): {e}",
                    ct
                ));
            }
        }
    }

    merged.detection_confidence = max_confidence;
    tracing::info!(
        total_transactions = merged.transactions.len(),
        total_holdings = merged.holdings.len(),
        total_investments = merged.investments.len(),
        detected_bank = ?merged.detected_bank,
        detection_confidence = merged.detection_confidence,
        completed,
        "parse: complete"
    );
    Ok(merged)
}

async fn extract_single_file(
    doc: &DocumentInput,
    content_type: &ContentType,
    user_hint: Option<&str>,
    period: Option<&SnapshotPeriod>,
    provider: Arc<dyn LlmProvider>,
    agent_override: Option<Agent>,
) -> Result<ExtractionResult> {
    use crate::importers::pricing::parser_call_cost;
    match content_type {
        ContentType::Transactions => match doc.format {
            FileFormat::Pdf | FileFormat::Image => {
                let parser = PdfStatementParser::new(provider);
                let (parsed, call) = parser
                    .parse(&doc.raw_bytes, &doc.filename, user_hint, agent_override)
                    .await?;
                let cost = parser_call_cost("pdf_transactions", &call);
                Ok(ExtractionResult {
                    transactions: parsed.rows,
                    holdings: vec![],
                    investments: vec![],
                    detected_bank: parsed.detected_bank,
                    detection_confidence: parsed.detection_confidence,
                    calls: vec![cost],
                })
            }
            FileFormat::Csv | FileFormat::Excel => {
                let parser = crate::importers::llm_parser::LlmStatementParser::new(provider);
                let (parsed, call) = parser
                    .parse(&doc.text_content, &doc.filename, user_hint, agent_override)
                    .await?;
                let cost = parser_call_cost("csv_transactions", &call);
                Ok(ExtractionResult {
                    transactions: parsed.rows,
                    holdings: vec![],
                    investments: vec![],
                    detected_bank: parsed.detected_bank,
                    detection_confidence: parsed.detection_confidence,
                    calls: vec![cost],
                })
            }
        },
        ContentType::Holdings => match doc.format {
            FileFormat::Pdf | FileFormat::Image => match period {
                Some(p) => {
                    let parser = PdfPeriodicHoldingsParser::new(provider);
                    let (parsed, call) = parser
                        .extract(&doc.raw_bytes, &doc.filename, p, user_hint, agent_override)
                        .await?;
                    let cost = parser_call_cost("pdf_periodic_holdings", &call);
                    let holdings = convert_parsed_holdings(&parsed)?;
                    Ok(ExtractionResult {
                        transactions: vec![],
                        holdings,
                        investments: vec![],
                        detected_bank: BankFormat::Unknown,
                        detection_confidence: parsed.detection_confidence,
                        calls: vec![cost],
                    })
                }
                None => {
                    let parser = PdfHoldingsParser::new(provider);
                    let (parsed, call) = parser
                        .extract(&doc.raw_bytes, &doc.filename, user_hint, agent_override)
                        .await?;
                    let cost = parser_call_cost("pdf_holdings", &call);
                    let holdings = convert_parsed_holdings(&parsed)?;
                    Ok(ExtractionResult {
                        transactions: vec![],
                        holdings,
                        investments: vec![],
                        detected_bank: BankFormat::Unknown,
                        detection_confidence: parsed.detection_confidence,
                        calls: vec![cost],
                    })
                }
            },
            FileFormat::Csv | FileFormat::Excel => match period {
                Some(p) => {
                    let parser = LlmPeriodicHoldingsParser::new(provider);
                    let (parsed, call) = parser
                        .extract_periodic_holdings(
                            &doc.text_content,
                            &doc.filename,
                            p,
                            user_hint,
                            agent_override,
                        )
                        .await?;
                    let cost = parser_call_cost("csv_periodic_holdings", &call);
                    let holdings = convert_parsed_holdings(&parsed)?;
                    Ok(ExtractionResult {
                        transactions: vec![],
                        holdings,
                        investments: vec![],
                        detected_bank: BankFormat::Unknown,
                        detection_confidence: parsed.detection_confidence,
                        calls: vec![cost],
                    })
                }
                None => {
                    let parser = LlmHoldingsParser::new(provider);
                    let (parsed, call) = parser
                        .extract_holdings(
                            &doc.text_content,
                            &doc.filename,
                            user_hint,
                            agent_override,
                        )
                        .await?;
                    let cost = parser_call_cost("csv_holdings", &call);
                    let holdings = convert_parsed_holdings(&parsed)?;
                    Ok(ExtractionResult {
                        transactions: vec![],
                        holdings,
                        investments: vec![],
                        detected_bank: BankFormat::Unknown,
                        detection_confidence: parsed.detection_confidence,
                        calls: vec![cost],
                    })
                }
            },
        },
        ContentType::Investments => match doc.format {
            FileFormat::Pdf | FileFormat::Image => {
                let parser = PdfInvestmentsParser::new(provider);
                let (parsed, call) = parser
                    .extract(&doc.raw_bytes, &doc.filename, user_hint, agent_override)
                    .await?;
                let cost = parser_call_cost("pdf_investments", &call);
                Ok(ExtractionResult {
                    transactions: vec![],
                    holdings: vec![],
                    investments: parsed.rows,
                    detected_bank: BankFormat::Unknown,
                    detection_confidence: parsed.detection_confidence,
                    calls: vec![cost],
                })
            }
            FileFormat::Csv | FileFormat::Excel => {
                let parser = LlmInvestmentsParser::new(provider);
                let (parsed, call) = parser
                    .extract_investments(
                        &doc.text_content,
                        &doc.filename,
                        user_hint,
                        agent_override,
                    )
                    .await?;
                let cost = parser_call_cost("csv_investments", &call);
                Ok(ExtractionResult {
                    transactions: vec![],
                    holdings: vec![],
                    investments: parsed.rows,
                    detected_bank: BankFormat::Unknown,
                    detection_confidence: parsed.detection_confidence,
                    calls: vec![cost],
                })
            }
        },
        ContentType::Unknown => Err(anyhow!("cannot extract from Unknown content type")),
    }
}

// ── Known-holdings lookup ──────────────────────────────────────────────────

/// Latest open snapshot per distinct (symbol, sub_account) for one account,
/// shaped for the holdings preview's symbol picker and diff column. Silent on
/// errors: an empty list just means the picker falls back to free-text.
fn load_known_holdings(db: &Db, account_id: &str) -> Vec<KnownHolding> {
    let today = chrono::Local::now().date_naive();
    db.get_holdings_for_summary(today, None)
        .map(|rows| {
            rows.into_iter()
                .filter(|r| r.holding.account_id == account_id && !r.holding.is_closed)
                .map(|r| KnownHolding {
                    symbol: r.holding.symbol,
                    name: r.holding.name,
                    holding_type: r.holding.holding_type,
                    currency: r.holding.currency,
                    sub_account: r.holding.sub_account,
                    last_value: r.holding.value.to_string(),
                    last_as_of: r.holding.as_of.format("%Y-%m-%d").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

// ── Holdings conversion ─────────────────────────────────────────────────────

pub(crate) fn convert_parsed_holdings(parsed: &ParsedHoldings) -> Result<Vec<Holding>> {
    let now = Local::now().naive_local();
    let mut holdings = Vec::new();
    for row in &parsed.rows {
        if let Some(holding) = convert_holding_row(row, now)? {
            holdings.push(holding);
        }
    }
    Ok(holdings)
}

/// Lenient variant used by the unified parser: an unreadable row drops that
/// row only, and the second return value carries user-facing drop notes.
pub(crate) fn convert_parsed_holdings_lenient(
    parsed: &ParsedHoldings,
) -> (Vec<Holding>, Vec<String>) {
    let now = Local::now().naive_local();
    let mut holdings = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    for row in &parsed.rows {
        match convert_holding_row(row, now) {
            Ok(Some(holding)) => holdings.push(holding),
            Ok(None) => {}
            Err(e) => dropped.push(e.to_string()),
        }
    }
    let mut notes = Vec::new();
    if !dropped.is_empty() {
        let examples = dropped
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        notes.push(format!(
            "dropped {} holding rows with unreadable values (examples: {})",
            dropped.len(),
            examples
        ));
    }
    (holdings, notes)
}

fn convert_holding_row(
    row: &ParsedHoldingRow,
    now: chrono::NaiveDateTime,
) -> Result<Option<Holding>> {
    if row.row_confidence < 0.70 {
        return Ok(None);
    }

    let holding_type = parse_holding_type_fuzzy(&row.holding_type);
    let quantity: Decimal = row
        .quantity
        .parse()
        .map_err(|_| anyhow!("invalid quantity '{}' for {}", row.quantity, row.symbol))?;
    let price_per_unit: Option<Decimal> = row
        .price_per_unit
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<Decimal>()
                .map_err(|_| anyhow!("invalid price_per_unit '{}' for {}", s, row.symbol))
        })
        .transpose()?;
    let value: Decimal = match (&row.value, &price_per_unit) {
        (Some(v), _) => v
            .parse::<Decimal>()
            .map_err(|_| anyhow!("invalid value '{}' for {}", v, row.symbol))?,
        (None, Some(ppu)) => quantity * ppu,
        (None, None) => {
            tracing::warn!(symbol = %row.symbol, "skipping holding: no value and no price_per_unit");
            return Ok(None);
        }
    };

    let as_of = match row
        .as_of
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => now,
        Some(raw) => parse_snapshot_date(raw)
            .ok_or_else(|| anyhow!("invalid as_of '{raw}' for {}", row.symbol))?,
    };

    Ok(Some(Holding {
        account_id: String::new(),
        symbol: row.symbol.clone(),
        name: row.name.clone(),
        holding_type,
        quantity,
        price_per_unit,
        value,
        currency: row.currency.clone(),
        as_of,
        short_name: Some(row.symbol.clone()),
        sub_account: row.sub_account.clone(),
        is_closed: false,
        derived: row.derived,
        source_document_ids: Vec::new(),
        source_file: row.source_file.clone(),
    }))
}

/// A snapshot's `as_of`: a date, or a datetime of which only the day counts.
/// Snapshots sit at the end of their day.
fn parse_snapshot_date(raw: &str) -> Option<chrono::NaiveDateTime> {
    let day = raw.get(..10).unwrap_or(raw);
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(23, 59, 59))
}

fn parse_holding_type_fuzzy(s: &str) -> HoldingType {
    match s.to_ascii_lowercase().as_str() {
        "stock" | "equity" | "share" | "shares" => HoldingType::Stock,
        "etf" | "exchange_traded_fund" => HoldingType::Etf,
        "fund" | "mutual_fund" | "unit_trust" | "oeic" => HoldingType::Fund,
        "bond" | "gilt" | "fixed_income" => HoldingType::Bond,
        "crypto" | "cryptocurrency" | "digital_asset" => HoldingType::Crypto,
        "cash" | "money" | "deposit" => HoldingType::Cash,
        "property" | "real_estate" | "reit" => HoldingType::Property,
        "loan" | "debt" | "liability" | "credit" | "credit_card" => HoldingType::Debt,
        _ => HoldingType::Stock,
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_result_has_investments_field() {
        let result = ExtractionResult {
            transactions: vec![],
            holdings: vec![],
            investments: vec![],
            detected_bank: BankFormat::Unknown,
            detection_confidence: 0.0,
            calls: vec![],
        };
        assert!(result.investments.is_empty());
    }

    #[test]
    fn test_to_content_types_includes_investments() {
        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig::default(),
            investments: true,
        };
        assert_eq!(rt.to_content_types(), vec![ContentType::Investments]);
    }

    #[test]
    fn test_parse_holding_type_fuzzy() {
        assert_eq!(parse_holding_type_fuzzy("stock"), HoldingType::Stock);
        assert_eq!(parse_holding_type_fuzzy("ETF"), HoldingType::Etf);
        assert_eq!(parse_holding_type_fuzzy("equity"), HoldingType::Stock);
        assert_eq!(parse_holding_type_fuzzy("mutual_fund"), HoldingType::Fund);
        assert_eq!(parse_holding_type_fuzzy("CRYPTO"), HoldingType::Crypto);
        assert_eq!(parse_holding_type_fuzzy("loan"), HoldingType::Debt);
        assert_eq!(parse_holding_type_fuzzy("credit_card"), HoldingType::Debt);
        assert_eq!(parse_holding_type_fuzzy("liability"), HoldingType::Debt);
        assert_eq!(
            parse_holding_type_fuzzy("unknown_thing"),
            HoldingType::Stock
        );
    }

    #[test]
    fn test_return_type_is_valid() {
        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig::default(),
            investments: false,
        };
        assert!(!rt.is_valid());

        let rt = ReturnType {
            tax_documents: None,
            transactions: true,
            holdings: HoldingsReturnConfig::default(),
            investments: false,
        };
        assert!(rt.is_valid());

        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig {
                enabled: true,
                period: None,
            },
            investments: false,
        };
        assert!(rt.is_valid());

        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig::default(),
            investments: true,
        };
        assert!(rt.is_valid());
    }

    #[test]
    fn test_return_type_to_content_types() {
        let rt = ReturnType {
            tax_documents: None,
            transactions: true,
            holdings: HoldingsReturnConfig::default(),
            investments: false,
        };
        assert_eq!(rt.to_content_types(), vec![ContentType::Transactions]);

        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig {
                enabled: true,
                period: None,
            },
            investments: false,
        };
        assert_eq!(rt.to_content_types(), vec![ContentType::Holdings]);

        let rt = ReturnType {
            tax_documents: None,
            transactions: true,
            holdings: HoldingsReturnConfig {
                enabled: true,
                period: None,
            },
            investments: false,
        };
        assert_eq!(
            rt.to_content_types(),
            vec![ContentType::Transactions, ContentType::Holdings]
        );

        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig::default(),
            investments: true,
        };
        assert_eq!(rt.to_content_types(), vec![ContentType::Investments]);

        let rt = ReturnType {
            tax_documents: None,
            transactions: true,
            holdings: HoldingsReturnConfig {
                enabled: true,
                period: None,
            },
            investments: true,
        };
        assert_eq!(
            rt.to_content_types(),
            vec![
                ContentType::Transactions,
                ContentType::Holdings,
                ContentType::Investments
            ]
        );

        let rt = ReturnType {
            tax_documents: None,
            transactions: false,
            holdings: HoldingsReturnConfig::default(),
            investments: false,
        };
        assert_eq!(rt.to_content_types(), vec![ContentType::Unknown]);
    }

    #[test]
    fn test_parse_hints_deserialization() {
        let json = r#"{"return_type": {"transactions": true, "holdings": {"enabled": false}, "investments": false}, "hint": "ignore pending"}"#;
        let hints: ParseHints = serde_json::from_str(json).unwrap();
        assert!(hints.return_type.transactions);
        assert!(!hints.return_type.holdings.enabled);
        assert_eq!(hints.hint, Some("ignore pending".to_string()));
    }

    #[test]
    fn test_parse_hints_rejects_old_format() {
        let json = r#"{"institution": "monzo", "expected_data": ["transactions"]}"#;
        let result: Result<ParseHints, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_period_requires_transactions_or_investments() {
        // period=Some needs transactions OR investments; with both disabled it is
        // invalid per the route handler validation.
        let hints = ParseHints {
            return_type: ReturnType {
                tax_documents: None,
                transactions: false,
                holdings: HoldingsReturnConfig {
                    enabled: true,
                    period: Some(SnapshotPeriod::Monthly),
                },
                investments: false,
            },
            experimental: None,
            hint: None,
        };
        // is_valid() passes (holdings.enabled=true) but the route rejects period when
        // neither transactions nor investments is enabled.
        assert!(hints.return_type.is_valid());
        assert!(hints.return_type.holdings.period.is_some());
        assert!(!hints.return_type.transactions);
        assert!(!hints.return_type.investments);
    }

    #[test]
    fn test_convert_parsed_holdings_skips_low_confidence() {
        let parsed = ParsedHoldings {
            detection_confidence: 0.95,
            rows: vec![
                super::super::holdings_parser::ParsedHoldingRow {
                    symbol: "VUSA".to_string(),
                    name: "Vanguard S&P 500".to_string(),
                    holding_type: "etf".to_string(),
                    quantity: "50".to_string(),
                    price_per_unit: Some("76.32".to_string()),
                    value: Some("3816.00".to_string()),
                    currency: "GBP".to_string(),
                    sub_account: None,
                    as_of: None,
                    row_confidence: 0.95,
                    derived: false,
                    source_file: None,
                },
                super::super::holdings_parser::ParsedHoldingRow {
                    symbol: "BAD".to_string(),
                    name: "Low confidence".to_string(),
                    holding_type: "stock".to_string(),
                    quantity: "1".to_string(),
                    price_per_unit: None,
                    value: Some("1.00".to_string()),
                    currency: "GBP".to_string(),
                    sub_account: None,
                    as_of: None,
                    row_confidence: 0.50,
                    derived: false,
                    source_file: None,
                },
            ],
        };

        let result = convert_parsed_holdings(&parsed).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].symbol, "VUSA");
    }

    #[test]
    fn test_convert_parsed_holdings_value_computed_from_price() {
        let parsed = ParsedHoldings {
            detection_confidence: 0.95,
            rows: vec![super::super::holdings_parser::ParsedHoldingRow {
                symbol: "AAPL".to_string(),
                name: "Apple Inc".to_string(),
                holding_type: "stock".to_string(),
                quantity: "10".to_string(),
                price_per_unit: Some("150.00".to_string()),
                value: None,
                currency: "USD".to_string(),
                sub_account: None,
                as_of: None,
                row_confidence: 0.90,
                derived: false,
                source_file: None,
            }],
        };

        let result = convert_parsed_holdings(&parsed).unwrap();
        assert_eq!(result.len(), 1);
        let expected: Decimal = "1500.00".parse().unwrap();
        assert_eq!(result[0].value, expected);
    }

    #[test]
    fn test_convert_parsed_holdings_skips_when_no_value_and_no_price() {
        let parsed = ParsedHoldings {
            detection_confidence: 0.95,
            rows: vec![super::super::holdings_parser::ParsedHoldingRow {
                symbol: "MYSTERY".to_string(),
                name: "Unknown Asset".to_string(),
                holding_type: "stock".to_string(),
                quantity: "5".to_string(),
                price_per_unit: None,
                value: None,
                currency: "GBP".to_string(),
                sub_account: None,
                as_of: None,
                row_confidence: 0.85,
                derived: false,
                source_file: None,
            }],
        };

        let result = convert_parsed_holdings(&parsed).unwrap();
        assert_eq!(
            result.len(),
            0,
            "row with no value and no price should be skipped"
        );
    }

    fn guard_test_db() -> (Db, tempfile::NamedTempFile) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let db = Db::open(file.path()).unwrap();
        db.create_account(&crate::model::Account {
            id: "acct".to_string(),
            name: "Test".to_string(),
            institution: "Test Bank".to_string(),
            account_type: crate::model::AccountType::Checking,
            currency: "GBP".to_string(),
            balance: None,
            balance_date: None,
            is_active: true,
            notes: None,
            profile_ids: vec!["default".to_string()],
            is_stale: None,
            is_available: true,
        })
        .unwrap();
        (db, file)
    }

    fn cash_snapshot(value: &str, day: &str, derived: bool) -> Holding {
        Holding {
            account_id: "acct".to_string(),
            symbol: "_CASH".to_string(),
            name: "Cash".to_string(),
            holding_type: HoldingType::Cash,
            quantity: Decimal::ZERO,
            price_per_unit: None,
            value: value.parse().unwrap(),
            currency: "GBP".to_string(),
            as_of: chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(23, 59, 59)
                .unwrap(),
            short_name: None,
            sub_account: None,
            is_closed: false,
            derived,
            source_document_ids: Vec::new(),
            source_file: None,
        }
    }

    fn statement_row(date: &str, amount: &str) -> UnifiedStatementRow {
        UnifiedStatementRow {
            date: chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S").unwrap(),
            description: "Row".to_string(),
            amount: amount.parse().unwrap(),
            currency: "GBP".to_string(),
            fitid: None,
            category: None,
            merchant: None,
            counterparty: None,
            transaction_type: None,
            balance_after: None,
            notes: None,
            reference: None,
            row_confidence: 0.95,
            category_id: None,
            category_confidence: None,
            source_file: None,
        }
    }

    fn preview_of(db: &Db, extraction: ExtractionResult) -> IngestionPreview {
        build_multi_preview(
            extraction,
            "acct",
            "Test Bank",
            1,
            db,
            0,
            &std::collections::HashMap::new(),
            &[],
        )
        .unwrap()
    }

    fn extraction_of(
        transactions: Vec<UnifiedStatementRow>,
        holdings: Vec<Holding>,
        investments: Vec<ParsedInvestmentRow>,
    ) -> ExtractionResult {
        ExtractionResult {
            transactions,
            holdings,
            investments,
            detected_bank: BankFormat::Unknown,
            detection_confidence: 1.0,
            calls: vec![],
        }
    }

    fn event_row(event_type: &str, fee: &str) -> ParsedInvestmentRow {
        ParsedInvestmentRow {
            event_type: event_type.to_string(),
            symbol: "PLTR".to_string(),
            date: "2026-12-08T00:00:00".to_string(),
            quantity: "135".to_string(),
            price_per_share: "184.42".to_string(),
            total_value: None,
            fee: fee.to_string(),
            currency: "USD".to_string(),
            fee_currency: Some("USD".to_string()),
            notes: None,
            row_confidence: 0.95,
            source_file: None,
        }
    }

    #[test]
    fn a_zero_fee_is_sent_as_no_fee_for_transfers_and_vests_only() {
        let (db, _file) = guard_test_db();
        let preview = preview_of(
            &db,
            extraction_of(
                vec![],
                vec![],
                vec![
                    event_row("transfer", "0"),
                    event_row("vest", "0.00"),
                    event_row("buy", "0"),
                ],
            ),
        );
        let events = preview.investments.payload.unwrap().events;
        assert_eq!(events[0].fee, None);
        assert_eq!(events[0].fee_currency, None);
        assert_eq!(events[1].fee, None);
        assert_eq!(events[2].fee.as_deref(), Some("0"));
        assert_eq!(events[2].fee_currency.as_deref(), Some("USD"));
    }

    #[test]
    fn a_batch_where_every_event_is_an_error_says_so() {
        let (db, _file) = guard_test_db();
        let mut bad = event_row("buy", "0");
        bad.date = "10th December".to_string();
        let preview = preview_of(&db, extraction_of(vec![], vec![], vec![bad.clone(), bad]));
        assert_eq!(preview.investments.rows.len(), 2);
        assert!(
            preview
                .metadata
                .notes
                .iter()
                .any(|n| n.contains("all 2 investment rows failed validation")),
            "{:?}",
            preview.metadata.notes
        );

        let preview = preview_of(
            &db,
            extraction_of(vec![], vec![], vec![event_row("buy", "0")]),
        );
        assert!(preview.metadata.notes.is_empty());
    }

    #[test]
    fn a_computed_balance_never_overwrites_a_stored_one() {
        let (db, _file) = guard_test_db();
        db.upsert_holdings("acct", &[cash_snapshot("5138.16", "2026-09-30", false)])
            .unwrap();
        let preview = preview_of(
            &db,
            extraction_of(
                vec![],
                vec![cash_snapshot("5137.16", "2026-09-30", true)],
                vec![],
            ),
        );
        let row = &preview.holdings.rows[0];
        assert_eq!(row.status, "duplicate");
        assert_eq!(row.existing_value.as_deref(), Some("5138.16"));
        assert!(preview.holdings.payload.unwrap().holdings.is_empty());
        assert!(
            preview
                .metadata
                .notes
                .iter()
                .any(|n| n.contains("kept the stored value"))
        );

        let preview = preview_of(
            &db,
            extraction_of(
                vec![],
                vec![cash_snapshot("5137.16", "2026-09-30", false)],
                vec![],
            ),
        );
        assert_eq!(
            preview.holdings.rows[0].status, "modify",
            "a balance read from a document can still correct a stored one"
        );
    }

    #[test]
    fn a_derived_balance_that_does_not_reconcile_is_dropped_with_the_figure_it_should_be() {
        let (db, _file) = guard_test_db();
        db.upsert_holdings("acct", &[cash_snapshot("5022.89", "2026-11-11", false)])
            .unwrap();
        let transactions = vec![
            statement_row("2026-11-12T00:00:00", "11377.65"),
            statement_row("2026-11-25T00:00:00", "-6500"),
            statement_row("2026-12-01T00:00:00", "-1"),
        ];
        let preview = preview_of(
            &db,
            extraction_of(
                transactions.clone(),
                vec![
                    cash_snapshot("9899.54", "2026-11-30", true),
                    cash_snapshot("5000", "2026-12-31", false),
                ],
                vec![],
            ),
        );
        assert_eq!(
            preview.holdings.rows.len(),
            1,
            "the unreconciled row is gone"
        );
        assert_eq!(preview.holdings.rows[0].as_of, "2026-12-31T23:59:59");
        assert!(
            preview.metadata.notes.iter().any(|n| n.contains("9900.54")),
            "{:?}",
            preview.metadata.notes
        );

        let preview = preview_of(
            &db,
            extraction_of(
                transactions,
                vec![cash_snapshot("9900.54", "2026-11-30", true)],
                vec![],
            ),
        );
        assert_eq!(preview.holdings.rows.len(), 1);
        assert_eq!(preview.holdings.rows[0].status, "new");
    }

    #[test]
    fn a_snapshot_date_that_cannot_be_read_is_an_error_not_today() {
        let row = |as_of: &str| super::super::holdings_parser::ParsedHoldingRow {
            symbol: "_CASH".to_string(),
            name: "Cash".to_string(),
            holding_type: "cash".to_string(),
            quantity: "0".to_string(),
            price_per_unit: None,
            value: Some("10".to_string()),
            currency: "GBP".to_string(),
            sub_account: None,
            as_of: Some(as_of.to_string()),
            row_confidence: 0.9,
            derived: false,
            source_file: None,
        };
        let parsed = ParsedHoldings {
            detection_confidence: 1.0,
            rows: vec![
                row("2026-11-30"),
                row("2026-11-30T00:00:00"),
                row("last Friday"),
            ],
        };
        let (holdings, notes) = convert_parsed_holdings_lenient(&parsed);
        assert_eq!(holdings.len(), 2);
        assert_eq!(holdings[1].as_of.to_string(), "2026-11-30 23:59:59");
        assert!(notes[0].contains("invalid as_of 'last Friday'"));
    }

    /// The web UI finds a preview row's payload entry by counting the non-error
    /// rows before it (`frontend/src/pages/import/preview/payload_index.ts`), so
    /// the payload must be exactly the non-error rows, duplicates included, in
    /// preview order. An investment row the preview cannot read, at full
    /// confidence, used to stay in the payload and shift every later index.
    #[test]
    fn payload_is_every_non_error_row_in_preview_order() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let db = Db::open(file.path()).unwrap();
        db.create_account(&crate::model::Account {
            id: "acct".to_string(),
            name: "Test".to_string(),
            institution: "Test Bank".to_string(),
            account_type: crate::model::AccountType::Investment,
            currency: "GBP".to_string(),
            balance: None,
            balance_date: None,
            is_active: true,
            notes: None,
            profile_ids: vec!["default".to_string()],
            is_stale: None,
            is_available: true,
        })
        .unwrap();

        let tx =
            |date: &str, description: &str, amount: &str, confidence: f32| UnifiedStatementRow {
                date: chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%dT%H:%M:%S").unwrap(),
                description: description.to_string(),
                amount: amount.parse().unwrap(),
                currency: "GBP".to_string(),
                fitid: None,
                category: None,
                merchant: None,
                counterparty: None,
                transaction_type: None,
                balance_after: None,
                notes: None,
                reference: None,
                row_confidence: confidence,
                category_id: None,
                category_confidence: None,
                source_file: None,
            };
        let event = |event_type: &str, date: &str, confidence: f32| ParsedInvestmentRow {
            event_type: event_type.to_string(),
            symbol: "VUSA".to_string(),
            date: date.to_string(),
            quantity: "10".to_string(),
            price_per_share: "76.32".to_string(),
            total_value: None,
            fee: "0".to_string(),
            currency: "GBP".to_string(),
            fee_currency: None,
            notes: None,
            row_confidence: confidence,
            source_file: None,
        };

        // Already stored, so each preview opens with a duplicate row.
        db.insert_transactions_bulk(
            "acct",
            &[ImportTransaction {
                date: chrono::NaiveDate::from_ymd_opt(2026, 7, 1)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap(),
                description: "Rent".to_string(),
                amount: "-900".parse().unwrap(),
                currency: Some("GBP".to_string()),
                category_id: None,
                category_source: None,
                notes: None,
                is_recurring: None,
                exclude_from_summary: None,
                source_document_ids: vec![],
            }],
        )
        .unwrap();
        db.create_investment_event(&CreateInvestmentEventBody {
            account_id: "acct".to_string(),
            event_type: "buy".to_string(),
            symbol: "VUSA".to_string(),
            date: "2026-07-01T00:00:00".to_string(),
            quantity: "10".to_string(),
            price_per_share: "76.32".to_string(),
            fee: None,
            currency: "GBP".to_string(),
            fee_currency: None,
            notes: None,
            source_document_ids: vec![],
        })
        .unwrap();

        let extraction = ExtractionResult {
            transactions: vec![
                tx("2026-07-01T00:00:00", "Rent", "-900", 0.95),
                tx("2026-07-02T00:00:00", "Unreadable", "-1", 0.1),
                tx("2026-07-02T00:00:00", "Coffee", "-3.20", 0.95),
                tx("2026-07-03T00:00:00", "Taxi", "-15.50", 0.95),
            ],
            holdings: vec![],
            investments: vec![
                event("buy", "2026-07-01T00:00:00", 0.95),
                event("buy", "not a date", 0.95),
                event("buy", "2026-07-02T00:00:00", 0.1),
                event("sell", "2026-07-03T00:00:00", 0.95),
            ],
            detected_bank: BankFormat::Unknown,
            detection_confidence: 0.9,
            calls: vec![],
        };
        let preview = build_multi_preview(
            extraction,
            "acct",
            "Test Bank",
            1,
            &db,
            0,
            &std::collections::HashMap::new(),
            &[],
        )
        .unwrap();

        use TransactionPreviewStatus::{Duplicate, Error, New};
        let tx_result = &preview.transactions;
        let statuses: Vec<_> = tx_result.rows.iter().map(|r| r.status.clone()).collect();
        assert_eq!(statuses, vec![Duplicate, Error, New, New]);
        let payload: Vec<&str> = tx_result
            .payload
            .as_ref()
            .unwrap()
            .transactions
            .iter()
            .map(|t| t.description.as_str())
            .collect();
        assert_eq!(payload, vec!["Rent", "Coffee", "Taxi"]);

        let inv_result = &preview.investments;
        let statuses: Vec<_> = inv_result.rows.iter().map(|r| r.status.clone()).collect();
        assert_eq!(statuses, vec![Duplicate, Error, Error, New]);
        let payload: Vec<(&str, &str)> = inv_result
            .payload
            .as_ref()
            .unwrap()
            .events
            .iter()
            .map(|e| (e.event_type.as_str(), e.date.as_str()))
            .collect();
        assert_eq!(
            payload,
            vec![
                ("buy", "2026-07-01T00:00:00"),
                ("sell", "2026-07-03T00:00:00")
            ]
        );
    }
}
