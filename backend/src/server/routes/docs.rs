//! `GET /api/docs` — hand-crafted OpenAPI 3.1 spec.
//!
//! This endpoint is the self-describing contract external AI agents
//! use to discover the API without any out-of-band documentation. It
//! is a complete inventory of the API surface: every route under
//! `/api` is listed here with its method, params, auth, and response.
//! The spec intentionally embeds the full category taxonomy from
//! `backend/config/categories.yaml` so an agent can categorize new
//! transactions with zero extra fetches. The rich human-readable
//! contract, with full field-level schemas for every request and
//! response, lives in `docs/api.html`.

use std::sync::OnceLock;

use axum::Json;
use serde_json::{Value, json};

use crate::server::error::AppError;

/// Parsed at first request, cached forever: reading YAML on every hit
/// would be wasteful given the file is baked into the binary.
static CATEGORIES_JSON: OnceLock<Value> = OnceLock::new();

const CATEGORIES_YAML: &str = include_str!("../../../config/categories.yaml");

fn categories_json() -> &'static Value {
    CATEGORIES_JSON.get_or_init(|| {
        // If parsing fails we still want the docs endpoint to respond,
        // so fall back to an empty object instead of panicking.
        serde_yaml::from_str::<Value>(CATEGORIES_YAML).unwrap_or_else(|err| {
            tracing::warn!(?err, "failed to parse categories.yaml for /api/docs");
            json!({})
        })
    })
}

pub async fn openapi_spec() -> Result<Json<Value>, AppError> {
    let spec = json!({
        "openapi": "3.1.0",
        "info": {
            "title": "fynance API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": concat!(
                "Local-first personal finance tracker. All routes live under `/api`. ",
                "Browser requests from `127.0.0.1` need no auth. Programmatic clients ",
                "(scripts, agents) must supply `Authorization: Bearer fyn_...`. ",
                "Tokens are generated via `fynance token create`. ",
                "This spec is a complete inventory of the API surface; the rich ",
                "human-readable contract with full field-level schemas lives in ",
                "`docs/api.html`.",
            ),
        },
        "servers": [
            { "url": "http://localhost:7433", "description": "default local instance" }
        ],
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "fyn_<hex>",
                    "description": "API token created via `fynance token create --name <name>`."
                }
            },
            "schemas": {
                "Transaction": {
                    "type": "object",
                    "required": ["id", "date", "description", "amount", "currency", "account_id", "fingerprint", "is_recurring", "exclude_from_summary"],
                    "properties": {
                        "id": { "type": "string" },
                        "date": { "type": "string", "format": "date-time", "description": "ISO 8601 datetime (`YYYY-MM-DDTHH:MM:SS`)." },
                        "description": { "type": "string" },
                        "normalized": { "type": "string", "description": "Normalized merchant/description used for matching." },
                        "amount": {
                            "type": "string",
                            "description": "Decimal as string. Negative = money out, positive = money in."
                        },
                        "currency": { "type": "string", "example": "GBP" },
                        "account_id": { "type": "string" },
                        "category_id": {
                            "type": ["string", "null"],
                            "description": "FK to categories.id (a category UUID); only leaf nodes are valid. Resolve the display name from the categories list."
                        },
                        "category_source": {
                            "type": ["string", "null"],
                            "enum": ["rule", "agent", "manual", null],
                            "description": concat!(
                                "Where the category was assigned. ",
                                "`rule`: matched a config rule during CSV import. ",
                                "`agent`: set by an external AI agent via the API. ",
                                "`manual`: user-edited in the UI or CLI."
                            )
                        },
                        "confidence": { "type": ["number", "null"] },
                        "notes": { "type": ["string", "null"] },
                        "is_recurring": { "type": "boolean" },
                        "exclude_from_summary": {
                            "type": "boolean",
                            "description": "When true, the transaction is omitted from spending/budget summaries (e.g. transfers)."
                        },
                        "fingerprint": {
                            "type": "string",
                            "description": "Stable dedup hash of the date (not the time), the canonical amount, the account and the row's occurrence number among identical rows in its import."
                        },
                        "fitid": {
                            "type": ["string", "null"],
                            "description": "Financial institution transaction id from the source statement, when present."
                        },
                        "source_document_ids": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "IDs of the source documents (`documents.id`) this transaction was extracted from. Empty for manual / CSV / API imports with no document."
                        }
                    }
                },
                "ImportTransaction": {
                    "type": "object",
                    "required": ["date", "description", "amount"],
                    "properties": {
                        "date": { "type": "string", "format": "date-time", "description": "ISO 8601 datetime; date-only values are accepted and stored at `T00:00:00`." },
                        "description": { "type": "string" },
                        "amount": { "type": "string", "description": "Decimal string, signed. Negative = money out, positive = money in." },
                        "currency": { "type": ["string", "null"], "default": "GBP" },
                        "category_id": {
                            "type": ["string", "null"],
                            "description": "FK to categories.id (a leaf category UUID)."
                        },
                        "category_source": {
                            "type": ["string", "null"],
                            "enum": ["rule", "agent", "manual", null],
                            "default": "agent"
                        },
                        "notes": { "type": ["string", "null"] },
                        "is_recurring": { "type": ["boolean", "null"] },
                        "exclude_from_summary": { "type": ["boolean", "null"] },
                        "source_document_ids": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "IDs of the source documents (`documents.id`) this row was extracted from. Empty for manual rows."
                        }
                    }
                },
                "ImportResult": {
                    "type": "object",
                    "properties": {
                        "rows_total": { "type": "integer" },
                        "rows_inserted": { "type": "integer" },
                        "rows_duplicate": { "type": "integer" },
                        "filename": { "type": "string" },
                        "account_id": { "type": "string" }
                    }
                },
                "Error": {
                    "type": "object",
                    "properties": {
                        "error": { "type": "string" },
                        "code": { "type": "string" }
                    }
                },
                "S104PoolState": {
                    "type": "object",
                    "required": ["symbol", "current_shares", "total_allowable_expenditure", "average_cost_per_share"],
                    "properties": {
                        "symbol": { "type": "string" },
                        "current_shares": { "type": "string", "description": "Decimal as string." },
                        "total_allowable_expenditure": { "type": "string", "description": "Decimal as string, in the user's preferred (base) currency." },
                        "average_cost_per_share": { "type": "string", "description": "Decimal as string, in the user's preferred (base) currency." }
                    }
                },
                "CgtSummary": {
                    "type": "object",
                    "required": ["total_proceeds", "total_allowable_costs", "total_gains", "total_losses", "net_gain_loss", "base_currency"],
                    "properties": {
                        "total_proceeds": { "type": "string", "description": "Decimal as string, in base_currency." },
                        "total_allowable_costs": { "type": "string" },
                        "total_gains": { "type": "string" },
                        "total_losses": { "type": "string", "description": "Positive number (absolute losses)." },
                        "net_gain_loss": { "type": "string" },
                        "base_currency": { "type": "string", "example": "GBP", "description": "User's preferred currency." }
                    }
                },
                "SymbolSummary": {
                    "type": "object",
                    "required": ["symbol", "total_proceeds", "total_allowable_costs", "total_gains", "total_losses", "net_gain_loss", "original_currency"],
                    "properties": {
                        "symbol": { "type": "string" },
                        "total_proceeds": { "type": "string", "description": "Decimal in preferred currency." },
                        "total_allowable_costs": { "type": "string" },
                        "total_gains": { "type": "string" },
                        "total_losses": { "type": "string" },
                        "net_gain_loss": { "type": "string" },
                        "original_currency": { "type": "string", "description": "The symbol's trading currency." }
                    }
                },
                "CgtMatchDetail": {
                    "type": "object",
                    "required": ["quantity", "price"],
                    "properties": {
                        "acquisition_id": { "type": ["string", "null"] },
                        "acquisition_date": {
                            "type": ["string", "null"],
                            "description": "ISO 8601 datetime, the literal string 'S104 Pool' for pool matches, or null for unmatched remainders."
                        },
                        "quantity": { "type": "string" },
                        "price": { "type": "string", "description": "Per-share acquisition price. Native currency for Same-Day and 30-Day matches; the S104 average pool cost (in the preferred base currency) for S104 Pool matches." }
                    }
                },
                "CgtRealizedEvent": {
                    "type": "object",
                    "required": ["symbol", "disposal_id", "disposal_date", "quantity", "disposal_price", "proceeds", "cost_basis", "gain_loss", "rule_applied", "original_currency", "matches"],
                    "properties": {
                        "symbol": { "type": "string" },
                        "disposal_id": { "type": "string" },
                        "disposal_date": { "type": "string", "format": "date-time" },
                        "quantity": { "type": "string", "description": "Matched quantity. A single disposal split across rules produces one event per rule." },
                        "disposal_price": { "type": "string", "description": "Per share, in the trade's native currency (see original_currency)." },
                        "proceeds": { "type": "string", "description": "Matched quantity * disposal price, net of proportional fee, converted to the user's preferred (base) currency." },
                        "cost_basis": { "type": "string", "description": "Matched quantity * acquisition price, converted to the user's preferred (base) currency. Zero for Unmatched rule." },
                        "gain_loss": { "type": "string", "description": "proceeds - cost_basis, in the user's preferred (base) currency." },
                        "rule_applied": {
                            "type": "string",
                            "enum": ["Same-Day", "30-Day Rule", "S104 Pool", "Unmatched"]
                        },
                        "original_currency": { "type": "string", "description": "Source metadata: the currency the trade was denominated in. NOT a formatting label — proceeds, cost_basis and gain_loss are all in the user's preferred (base) currency. Only disposal_price is native." },
                        "matches": {
                            "type": "array",
                            "items": { "$ref": "#/components/schemas/CgtMatchDetail" }
                        }
                    }
                },
                "CgtDisposalGroup": {
                    "type": "object",
                    "description": concat!(
                        "`realized_events` rolled up by (symbol, disposal_date) into one row per actual ",
                        "sale — the honest answer to SA108 box 23 'number of disposals'. `realized_events` ",
                        "emits one row per matched bucket (same-day / 30-day / S104), so a single sale ",
                        "matching more than one rule becomes multiple rows there; this collapses those back ",
                        "into one, with the constituent rows carried through in `events`. Deliberately NOT ",
                        "grouped by rule_applied (realized_events already gives you that) or by rate band ",
                        "(a tax-computation concern, out of scope here).",
                    ),
                    "required": ["symbol", "disposal_date", "quantity", "proceeds", "cost_basis", "gain_loss", "original_currency", "events"],
                    "properties": {
                        "symbol": { "type": "string" },
                        "disposal_date": { "type": "string", "format": "date", "description": "The calendar day of the sale (YYYY-MM-DD). Date-only on purpose: UK capital gains are reckoned by day, so every sale of one holding on one date is a single disposal. The per-event disposal_date on CgtRealizedEvent keeps its full timestamp." },
                        "quantity": { "type": "string", "description": "Summed across every matched bucket for this disposal." },
                        "proceeds": { "type": "string", "description": "Summed proceeds, in the user's preferred (base) currency." },
                        "cost_basis": { "type": "string", "description": "Summed cost basis, in the user's preferred (base) currency." },
                        "gain_loss": { "type": "string", "description": "proceeds - cost_basis, in the user's preferred (base) currency." },
                        "original_currency": { "type": "string", "description": "Source metadata: the currency the constituent trades were denominated in. NOT a formatting label — every money field on this group is in the user's preferred (base) currency." },
                        "events": {
                            "type": "array",
                            "description": "The constituent realized_events rows this group rolls up.",
                            "items": { "$ref": "#/components/schemas/CgtRealizedEvent" }
                        }
                    }
                },
                "CapitalGainsResponse": {
                    "type": "object",
                    "required": ["summary", "symbol_summaries", "realized_events", "disposal_groups", "pools"],
                    "properties": {
                        "summary": { "$ref": "#/components/schemas/CgtSummary" },
                        "symbol_summaries": {
                            "type": "array",
                            "items": { "$ref": "#/components/schemas/SymbolSummary" }
                        },
                        "realized_events": {
                            "type": "array",
                            "items": { "$ref": "#/components/schemas/CgtRealizedEvent" }
                        },
                        "disposal_groups": {
                            "type": "array",
                            "description": "realized_events rolled up by (symbol, disposal_date) — one row per actual sale. Additive: use realized_events for the matching-rule breakdown, disposal_groups for the SA108-style disposal count.",
                            "items": { "$ref": "#/components/schemas/CgtDisposalGroup" }
                        },
                        "pools": {
                            "type": "array",
                            "items": { "$ref": "#/components/schemas/S104PoolState" }
                        }
                    }
                },
                "IncomeSource": {
                    "type": "object",
                    "description": "An employer or a business that produces income for one profile (plan 30). `account_ids` and `expense_category_map` apply to self_employment sources: outflows on those accounts are grouped by category and mapped to an expense line type.",
                    "required": ["id", "profile_id", "source_type", "name", "identifiers", "account_ids", "expense_category_map", "active", "created_at", "updated_at"],
                    "properties": {
                        "id": { "type": "string" },
                        "profile_id": { "type": "string" },
                        "source_type": { "type": "string", "enum": ["employment", "self_employment", "property", "other"], "description": "property and other are accepted but have no special summary in V1." },
                        "name": { "type": "string" },
                        "identifiers": { "type": "object", "description": "employment: paye_reference, payroll_id. self_employment: description, accounting_basis (`cash`)." },
                        "account_ids": { "type": "array", "items": { "type": "string" } },
                        "expense_category_map": { "type": "object", "additionalProperties": { "type": "string" }, "description": "category id to the expense line type it feeds. `uncategorized` maps transactions with no category." },
                        "active": { "type": "boolean" },
                        "notes": { "type": "string" },
                        "created_at": { "type": "string" },
                        "updated_at": { "type": "string" }
                    }
                },
                "IncomeSourcePayload": {
                    "type": "object",
                    "description": "Request body for POST /api/income-sources.",
                    "required": ["profile_id", "source_type", "name"],
                    "properties": {
                        "profile_id": { "type": "string" },
                        "source_type": { "type": "string", "enum": ["employment", "self_employment", "property", "other"] },
                        "name": { "type": "string" },
                        "identifiers": { "type": "object" },
                        "account_ids": { "type": "array", "items": { "type": "string" } },
                        "expense_category_map": { "type": "object", "additionalProperties": { "type": "string" } },
                        "active": { "type": "boolean", "default": true },
                        "notes": { "type": "string" }
                    }
                },
                "IncomeLineItem": {
                    "type": "object",
                    "required": ["id", "line_type", "amount", "currency", "basis", "investment_event_ids"],
                    "properties": {
                        "id": { "type": "string" },
                        "line_type": { "type": "string", "description": "See GET /api/income/line-types." },
                        "amount": { "type": "string", "description": "Decimal string, >= 0 (negative only on year_end_adjustment records)." },
                        "currency": { "type": "string", "example": "GBP" },
                        "basis": { "type": "string", "enum": ["period", "year_to_date"], "description": "year_to_date lines are stored but never summed." },
                        "label": { "type": "string", "description": "As printed on the document." },
                        "investment_event_ids": { "type": "array", "items": { "type": "string" }, "description": "rsu_vest_value only: the linked `vest` investment events (one payslip line can cover several vests)." }
                    }
                },
                "IncomeRecord": {
                    "type": "object",
                    "description": "One period of income for a source (a payslip month, a month of sales) with its line items embedded.",
                    "required": ["id", "source_id", "kind", "period_start", "period_end", "tax_year", "currency", "transaction_ids", "document_ids", "origin", "line_items", "created_at", "updated_at"],
                    "properties": {
                        "id": { "type": "string" },
                        "source_id": { "type": "string" },
                        "kind": { "type": "string", "enum": ["period", "year_end_adjustment"] },
                        "period_start": { "type": "string", "format": "date" },
                        "period_end": { "type": "string", "format": "date" },
                        "pay_date": { "type": "string", "format": "date", "description": "Employment: PAYE is by payment date." },
                        "tax_year": { "type": "string", "example": "2025-26", "description": "Derived server-side: employment by pay_date (else period_end), everything else by period_end." },
                        "currency": { "type": "string" },
                        "transaction_ids": { "type": "array", "items": { "type": "string" }, "description": "Linked bank credits. A deleted transaction is removed from this list." },
                        "document_ids": { "type": "array", "items": { "type": "string" } },
                        "origin": { "type": "string", "enum": ["manual", "parse", "adjustment"] },
                        "external_ref": { "type": "string", "description": "Optional external reference." },
                        "notes": { "type": "string" },
                        "line_items": { "type": "array", "items": { "$ref": "#/components/schemas/IncomeLineItem" } },
                        "created_at": { "type": "string" },
                        "updated_at": { "type": "string" }
                    }
                },
                "IncomeRecordPayload": {
                    "type": "object",
                    "description": "Request body for POST /api/income-records. Records made here are kind=period, origin=manual.",
                    "required": ["source_id", "period_start", "period_end"],
                    "properties": {
                        "source_id": { "type": "string" },
                        "period_start": { "type": "string", "format": "date" },
                        "period_end": { "type": "string", "format": "date" },
                        "pay_date": { "type": "string", "format": "date" },
                        "currency": { "type": "string", "default": "GBP" },
                        "transaction_ids": { "type": "array", "items": { "type": "string" } },
                        "document_ids": { "type": "array", "items": { "type": "string" } },
                        "notes": { "type": "string" },
                        "line_items": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["line_type", "amount"],
                                "properties": {
                                    "line_type": { "type": "string" },
                                    "amount": { "type": "string" },
                                    "currency": { "type": "string", "description": "Defaults to the record's currency." },
                                    "basis": { "type": "string", "enum": ["period", "year_to_date"], "default": "period" },
                                    "label": { "type": "string" },
                                    "investment_event_ids": { "type": "array", "items": { "type": "string" }, "description": "rsu_vest_value only. The older single `investment_event_id` is still accepted and merged in." }
                                }
                            }
                        }
                    }
                },
                "TaxDocumentsImportPayload": {
                    "type": "object",
                    "description": "Request body for POST /api/income-records/import: the reviewed drafts of a tax-document parse.",
                    "required": ["profile_id", "documents"],
                    "properties": {
                        "profile_id": { "type": "string" },
                        "documents": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["document_type", "source_name", "tax_year", "currency", "line_items"],
                                "properties": {
                                    "document_type": { "type": "string", "enum": ["payslip", "annual_certificate"], "description": "`annual_certificate` is a P60." },
                                    "source_name": { "type": "string", "description": "The employer." },
                                    "paye_reference": { "type": "string" },
                                    "tax_year": { "type": "string", "example": "2025-26" },
                                    "pay_date": { "type": "string", "format": "date" },
                                    "period_start": { "type": "string", "format": "date" },
                                    "period_end": { "type": "string", "format": "date" },
                                    "currency": { "type": "string" },
                                    "line_items": {
                                        "type": "array",
                                        "items": {
                                            "type": "object",
                                            "required": ["line_type", "amount", "basis"],
                                            "properties": {
                                                "line_type": { "type": "string" },
                                                "label": { "type": "string" },
                                                "amount": { "type": "string" },
                                                "basis": { "type": "string", "enum": ["period", "year_to_date"] }
                                            }
                                        }
                                    },
                                    "transaction_id": { "type": "string", "description": "The accepted net-pay bank credit." },
                                    "document_ids": { "type": "array", "items": { "type": "string" } },
                                    "notes": { "type": "string" }
                                }
                            }
                        }
                    }
                },
                "TaxDocumentsImportResult": {
                    "type": "object",
                    "required": ["inserted", "duplicates", "errors"],
                    "properties": {
                        "inserted": { "type": "integer", "description": "Records and checks written." },
                        "duplicates": { "type": "integer", "description": "Rows skipped because the same record was already saved." },
                        "errors": {
                            "type": "array",
                            "description": "Always present; empty when every row was written or skipped.",
                            "items": {
                                "type": "object",
                                "required": ["index", "reason"],
                                "properties": {
                                    "index": { "type": "integer", "description": "Position in the request's `documents`." },
                                    "reason": { "type": "string" }
                                }
                            }
                        }
                    }
                },
                "IncomeCheck": {
                    "type": "object",
                    "description": "A P60 or annual accounts kept as a reconciliation check: its printed figures are compared with the summed records and never added to them.",
                    "required": ["id", "source_id", "tax_year", "check_type", "figures", "document_ids", "created_at", "updated_at"],
                    "properties": {
                        "id": { "type": "string" },
                        "source_id": { "type": "string" },
                        "tax_year": { "type": "string", "example": "2025-26" },
                        "check_type": { "type": "string", "enum": ["p60", "annual_accounts"] },
                        "figures": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["line_type", "amount", "currency"],
                                "properties": {
                                    "line_type": { "type": "string" },
                                    "amount": { "type": "string" },
                                    "currency": { "type": "string" }
                                }
                            }
                        },
                        "document_ids": { "type": "array", "items": { "type": "string" } },
                        "notes": { "type": "string" },
                        "created_at": { "type": "string" },
                        "updated_at": { "type": "string" }
                    }
                },
                "VestCandidate": {
                    "type": "object",
                    "required": ["investment_event_id", "account_name", "symbol", "date", "quantity", "price_per_share", "currency", "value_gbp", "status"],
                    "properties": {
                        "investment_event_id": { "type": "string" },
                        "account_name": { "type": "string" },
                        "symbol": { "type": "string" },
                        "date": { "type": "string", "format": "date" },
                        "quantity": { "type": "string" },
                        "price_per_share": { "type": "string" },
                        "currency": { "type": "string" },
                        "value_gbp": { "type": "string", "description": "quantity x price at the vest-date rate, in the preferred currency." },
                        "line_item_id": { "type": "string", "description": "The record's rsu_vest_value line the server suggests this event for. Absent when the event is in no suggestion." },
                        "status": { "type": "string", "enum": ["matched", "mismatch"], "description": "matched when the suggested events of line_item_id together are within tolerance of that line; mismatch when line_item_id is absent." }
                    }
                },
                "TaxYearSummary": {
                    "type": "object",
                    "description": concat!(
                        "One profile's figures for a UK tax year (plan 30). Employment and self-employment ",
                        "are per source: SA102 and SA103S values summed from the records' period-basis, ",
                        "summed line items (taxable pay per record when present, else gross pay). Checks ",
                        "(P60, annual accounts) are compared with the sum and never added to it. Interest ",
                        "and Gift Aid come from the profile's accounts, with joint accounts split equally. ",
                        "`warnings` lists missing exchange rates; the amounts concerned are left out."
                    ),
                    "required": ["tax_year", "start_date", "end_date", "profile_id", "employment", "self_employment", "interest", "donations", "cgt_link", "warnings"],
                    "properties": {
                        "tax_year": { "type": "string", "example": "2025-26" },
                        "start_date": { "type": "string", "format": "date", "description": "6 April opening day." },
                        "end_date": { "type": "string", "format": "date", "description": "5 April closing day." },
                        "profile_id": { "type": "string" },
                        "employment": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "description": "source_id, name, paye_reference?, record_count, months_covered, boxes {pay, tax, student_loan, postgraduate_loan}, shown {gross_pay, employee_ni, employee_pension, rsu_vest_value, rsu_tax, net_pay}, check? {check_id, pay, tax, pay_difference, tax_difference, status: matched|gap|adjusted}, rsu [{record_id, line_item_id, vest_value, investment_event_ids, event_value? (sum), difference? (event_value - vest_value), status: unlinked|matched|mismatch}]."
                            }
                        },
                        "self_employment": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "description": "source_id, name, months_covered, turnover, expenses_by_line_type, total_expenses, net_profit, trading_allowance_better, bank_expenses {mapped_total, unmapped [{category_id, name, total}]}, info (costing totals, never summed), check? {check_id, turnover, expenses, turnover_difference, expenses_difference, status}."
                            }
                        },
                        "interest": { "$ref": "#/components/schemas/InterestSummary" },
                        "donations": { "$ref": "#/components/schemas/DonationSummary" },
                        "cgt_link": {
                            "type": "object",
                            "properties": {
                                "start_date": { "type": "string", "format": "date" },
                                "end_date": { "type": "string", "format": "date" }
                            }
                        },
                        "warnings": { "type": "array", "items": { "type": "string" } }
                    }
                },
                "TaxLiability": {
                    "type": "object",
                    "description": concat!(
                        "The whole self-assessment bill for one profile and tax year (plan 32): income tax ",
                        "(tapered personal allowance, basic/higher/additional bands, savings starting rate and ",
                        "personal savings allowance, dividend allowance and rates, Gift Aid band extension), ",
                        "Class 4 NIC, and CGT from the CGT engine, less PAYE, tax deducted at source and ",
                        "payments on account. Every figure is a decimal string in `currency`. `items` lists ",
                        "everything that fed the computation or was left out; `slices` is every taxable slice ",
                        "with its rate; `steps` is the plain-English working in reading order. England, Wales ",
                        "and Northern Ireland rates only."
                    ),
                    "required": ["tax_year", "profile_id", "start_date", "end_date", "currency", "items", "totals", "gift_aid", "adjusted_net_income", "personal_allowance", "taxable", "limits", "slices", "income_tax", "class4", "cgt", "total_liability", "tax_paid", "total_paid", "balance", "outcome", "payments_on_account", "student_loan", "parameters", "steps", "warnings"],
                    "properties": {
                        "tax_year": { "type": "string", "example": "2025-26" },
                        "profile_id": { "type": "string" },
                        "start_date": { "type": "string", "format": "date" },
                        "end_date": { "type": "string", "format": "date" },
                        "currency": { "type": "string", "description": "The preferred currency every amount is in." },
                        "items": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "description": "key, label, source (employment|self_employment|interest|dividends|donations|other), source_id?, amount, treatment (non_savings|savings|dividends|relief|excluded|info), note?."
                            }
                        },
                        "totals": { "type": "object", "description": "non_savings, savings, dividends, total_income." },
                        "gift_aid": { "type": "object", "description": "net_paid, gross (net / (1 - basic rate)), band_extension." },
                        "adjusted_net_income": { "type": "string" },
                        "personal_allowance": { "type": "object", "description": "standard, reduction (the taper), available, against_non_savings, against_savings, against_dividends." },
                        "taxable": { "type": "object", "description": "non_savings, savings, dividends, total, after the personal allowance." },
                        "limits": { "type": "object", "description": "basic_rate_limit and higher_rate_limit on taxable income, already widened by Gift Aid." },
                        "slices": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "description": "income_type (non_savings|savings|dividends), band (starting|personal_savings|dividend_allowance|basic|higher|additional), amount, rate, tax. Nil-rate slices are included because they still use band space."
                            }
                        },
                        "income_tax": { "type": "string" },
                        "class4": {
                            "type": "object",
                            "nullable": true,
                            "description": "profits, main_amount, main_rate, additional_amount, additional_rate, total. Null when the profile has no self-employment source. Class 2 is not included."
                        },
                        "cgt": {
                            "type": "object",
                            "description": "status (computed|unavailable|none), derived_headroom (unused basic rate band worked out here), stored_headroom (what the CGT report uses), computation? (the CGT TaxComputation), reason? (why unavailable), tax. When unavailable, CGT is left out of the totals and a warning says why."
                        },
                        "total_liability": { "type": "string", "description": "income_tax + class4 + cgt." },
                        "tax_paid": { "type": "array", "items": { "type": "object", "description": "key, label, amount: PAYE per employer, earlier_years_underpaid_in_code (a negative line, present when that input is above zero), tax deducted at source, payments on account paid." } },
                        "total_paid": { "type": "string" },
                        "balance": { "type": "string", "description": "total_liability - total_paid. Positive: due. Negative: a refund." },
                        "outcome": { "type": "string", "enum": ["due", "refund", "nil"] },
                        "balance_due_by": { "type": "string", "format": "date", "description": "31 January after the year ends. Present only when a balance is due." },
                        "payments_on_account": { "type": "object", "description": "required, relevant_amount, each, due_dates, reason. Information only: not part of the balance." },
                        "student_loan": { "type": "object", "description": "deducted_by_employer, postgraduate_deducted_by_employer, note. Information only." },
                        "parameters": { "type": "array", "items": { "type": "object", "description": "key, label, amount? or rate?: the statutory parameters used." } },
                        "steps": { "type": "array", "items": { "type": "object", "description": "key, label, amount?, detail?, kind (income|subtotal|deduction|tax|total|info)." } },
                        "warnings": { "type": "array", "items": { "type": "string" }, "description": "Only things that need attention for this profile and year. Empty when there are none." }
                    }
                },
                "InterestSummary": {
                    "type": "object",
                    "required": ["taxable_total", "non_taxable_total", "by_account"],
                    "properties": {
                        "taxable_total": { "type": "string" },
                        "non_taxable_total": { "type": "string" },
                        "by_account": {
                            "type": "array",
                            "description": "Only accounts with interest transactions in the range.",
                            "items": { "$ref": "#/components/schemas/InterestAccountTotal" }
                        }
                    }
                },
                "InterestAccountTotal": {
                    "type": "object",
                    "required": ["account_id", "account_name", "taxable", "non_taxable"],
                    "properties": {
                        "account_id": { "type": "string" },
                        "account_name": { "type": "string" },
                        "taxable": { "type": "string" },
                        "non_taxable": { "type": "string" }
                    }
                },
                "DonationSummary": {
                    "type": "object",
                    "description": "Gift Aid is the `donation_taxable` category type; only outflow legs count.",
                    "required": ["gift_aid_total", "non_gift_aid_total"],
                    "properties": {
                        "gift_aid_total": { "type": "string" },
                        "non_gift_aid_total": { "type": "string" }
                    }
                },
                "PensionReport": {
                    "type": "object",
                    "description": concat!(
                        "The whole pension position for one profile (plan 33): the tapered annual allowance ",
                        "per tax year with carry-forward, what is free to contribute now, the excluded ",
                        "transfer-ins and the pot. Every figure is a decimal string; converted amounts are in ",
                        "`currency`. England, Wales and Northern Ireland rules; the excess-contribution charge ",
                        "is not computed. The taper's threshold income is not adjusted for relief at source or ",
                        "salary sacrifice, and where a payslip carries no taxable-pay line (pay falls back to ",
                        "gross) net-pay contributions sit inside it."
                    ),
                    "required": ["profile_id", "currency", "current_tax_year", "generated_at", "lump_sum_allowance", "pot", "years", "available_now", "excluded_transfers", "warnings"],
                    "properties": {
                        "profile_id": { "type": "string" },
                        "currency": { "type": "string", "description": "The preferred currency every converted amount is in." },
                        "current_tax_year": { "type": "string", "example": "2026-27" },
                        "generated_at": { "type": "string", "description": "UTC, `YYYY-MM-DDTHH:MM:SS`." },
                        "lump_sum_allowance": { "type": "string", "nullable": true, "description": "The current year's maximum tax-free cash. Null when the current year has no pension parameters." },
                        "pot": {
                            "type": "object",
                            "nullable": true,
                            "description": "The profile's pension accounts: `value` (the sum in `currency`, null when no account has a balance), `as_of` (the earliest balance date behind the total, so it is never claimed fresher than its oldest account) and `accounts` (account_id, name, value in the account's own currency, currency). Null when the profile has no pension accounts."
                        },
                        "years": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "description": "One tax year, current first then the previous three, newest first: `tax_year`; `allowance` and `tapered_allowance` (null when the year has no pension parameters); `taper` (applies, threshold_income?, adjusted_income?, income_source liability|user|none, reduction); `input` (total, employee?, employer?, months of `YYYY-MM` amounts, oldest first); `unused` (max(0, tapered - input), null without parameters or without pension activity in or before the year); `carry_forward_from` (the previous three years, oldest first: tax_year and unused?); `carry_forward_available` (their sum; years without parameters or pension activity contribute nothing)."
                            }
                        },
                        "available_now": { "type": "object", "description": "this_year_unused?, carry_forward, total = max(0, tapered allowance + carry-forward - input), so an over-contribution eats the carry-forward first and the total floors at zero. Null when the current year has no pension parameters." },
                        "excluded_transfers": { "type": "object", "description": "total and rows (date `YYYY-MM-DD`, amount, note): the inflows whose notes mark them as transfer-ins, listed so nothing is hidden." },
                        "warnings": { "type": "array", "items": { "type": "string" }, "description": "Missing parameters, unassessed income, zero-filled months and over-contribution; the current year first." }
                    }
                },
                "PensionInputs": {
                    "type": "object",
                    "description": "One profile's pension income overrides for a tax year: when both figures are set they take precedence over the liability computation, so the taper can be corrected for partial, wrong or year-to-date payslips. NULL means not set.",
                    "required": ["profile_id", "tax_year"],
                    "properties": {
                        "profile_id": { "type": "string" },
                        "tax_year": { "type": "string", "example": "2024-25" },
                        "adjusted_income": { "type": "string", "nullable": true },
                        "threshold_income": { "type": "string", "nullable": true },
                        "updated_at": { "type": "string", "nullable": true, "description": "UTC, absent when never written." }
                    }
                },
                "PutPensionInputsPayload": {
                    "type": "object",
                    "description": "The body replaces the stored row: a field that is absent or null is stored as NULL (no override), so sending both figures keeps both and sending one null clears it.",
                    "required": ["profile_id", "tax_year"],
                    "properties": {
                        "profile_id": { "type": "string" },
                        "tax_year": { "type": "string", "example": "2024-25" },
                        "adjusted_income": { "type": "string", "nullable": true },
                        "threshold_income": { "type": "string", "nullable": true }
                    }
                }
            }
        },
        "paths": {
            "/api/health": {
                "get": {
                    "summary": "Readiness probe",
                    "responses": { "200": { "description": "Server is up" } }
                }
            },
            "/api/docs": {
                "get": {
                    "summary": "This OpenAPI spec",
                    "responses": { "200": { "description": "OpenAPI 3.1 document" } }
                }
            },
            "/api/accounts": {
                "get": {
                    "summary": "List accounts",
                    "parameters": [
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter accounts by profile." }
                    ],
                    "responses": { "200": { "description": "Array of accounts" } }
                },
                "post": {
                    "summary": "Create an account",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Created account" } }
                }
            },
            "/api/accounts/{id}": {
                "patch": {
                    "summary": "Update an account",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Updated account" } }
                },
                "delete": {
                    "summary": "Delete an account (soft-delete by default; ?hard=true removes the row)",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "hard", "in": "query", "schema": { "type": "boolean", "default": false },
                          "description": "Hard-delete the row instead of deactivating. Refuses if the account still has transactions, holdings, or investment events; its ingestion-checklist rows are removed with it." }
                    ],
                    "responses": {
                        "200": { "description": "Account deleted or deactivated" },
                        "409": { "description": "Account still has transactions, holdings, or investment events" }
                    }
                }
            },
            "/api/accounts/{id}/balance": {
                "patch": {
                    "summary": "Set an account's balance as of a date",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Balance updated" } }
                }
            },
            "/api/profiles": {
                "get": {
                    "summary": "List profiles",
                    "responses": { "200": { "description": "Array of profiles" } }
                },
                "post": {
                    "summary": "Create a profile",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Created profile" } }
                }
            },
            "/api/profiles/{id}": {
                "patch": {
                    "summary": "Update a profile",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Updated profile" } }
                },
                "delete": {
                    "summary": "Delete a profile",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Profile deleted" } }
                }
            },
            "/api/categories": {
                "get": {
                    "summary": "List categories (the full hierarchical taxonomy)",
                    "responses": { "200": { "description": "Array of categories" } }
                },
                "post": {
                    "summary": "Create a category",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Created category" } }
                }
            },
            "/api/categories/resolve": {
                "get": {
                    "summary": "Resolve a category id by name",
                    "parameters": [
                        { "name": "name", "in": "query", "required": true, "schema": { "type": "string" },
                          "description": "Category name to resolve to its id." }
                    ],
                    "responses": { "200": { "description": "Resolved category" }, "404": { "description": "No matching category" } }
                }
            },
            "/api/categories/{id}": {
                "get": {
                    "summary": "Get a category by id",
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Category" }, "404": { "description": "Not found" } }
                },
                "patch": {
                    "summary": "Update a category",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Updated category" } }
                },
                "delete": {
                    "summary": "Delete a category",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "hard", "in": "query", "schema": { "type": "boolean", "default": false },
                          "description": "When true, permanently delete the row instead of soft-deleting." }
                    ],
                    "responses": { "200": { "description": "Category deleted" } }
                }
            },
            "/api/transactions": {
                "get": {
                    "summary": "List transactions (paginated)",
                    "parameters": [
                        { "name": "start", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "accounts", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated account ids to include. `account_id` and `account` are accepted as aliases." },
                        { "name": "categories", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category ids to include." },
                        { "name": "category_types", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category_type values to include." },
                        { "name": "search", "in": "query", "schema": { "type": "string" }, "description": "Free-text search over description / merchant." },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." },
                        { "name": "category_source", "in": "query", "schema": { "type": "string", "enum": ["rule", "agent", "manual"] }, "description": "Filter by how the category was assigned." },
                        { "name": "sort", "in": "query", "schema": { "type": "string", "enum": ["date", "amount", "category"] }, "description": "Sort column (default: date)." },
                        { "name": "sort_dir", "in": "query", "schema": { "type": "string", "enum": ["asc", "desc"] }, "description": "Sort direction (default: desc)." },
                        { "name": "page", "in": "query", "schema": { "type": "integer", "default": 1 } },
                        { "name": "limit", "in": "query", "schema": { "type": "integer", "default": 25 } }
                    ],
                    "responses": {
                        "200": {
                            "description": "Paginated transaction list",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "array",
                                        "items": { "$ref": "#/components/schemas/Transaction" }
                                    }
                                }
                            }
                        }
                    }
                },
                "patch": {
                    "summary": "Bulk update transactions (re-categorize)",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "description": "Assign one leaf `category_id` to all transactions in `ids`.",
                                    "required": ["ids", "category_id"],
                                    "properties": {
                                        "ids": { "type": "array", "items": { "type": "string" } },
                                        "category_id": { "type": "string" }
                                    }
                                }
                            }
                        }
                    },
                    "responses": { "200": { "description": "Count of updated transactions" } }
                },
                "delete": {
                    "summary": "Bulk hard-delete transactions",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "description": "Either `{ ids: [...] }` to delete specific transactions, or `{ account_id }` to clear an account.",
                                    "properties": {
                                        "ids": { "type": "array", "items": { "type": "string" } },
                                        "account_id": { "type": "string" }
                                    }
                                }
                            }
                        }
                    },
                    "responses": { "200": { "description": "Count of deleted transactions" } }
                }
            },
            "/api/transactions/by-category": {
                "get": {
                    "summary": "Transactions grouped/summarised by category",
                    "parameters": [
                        { "name": "start", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "accounts", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated account ids. `account_id` and `account` are accepted as aliases." },
                        { "name": "categories", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category ids." },
                        { "name": "category_types", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category_type values." },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." },
                        { "name": "direction", "in": "query", "schema": { "type": "string", "enum": ["outflow", "income"] }, "description": "outflow or income. Omit for signed net sums." }
                    ],
                    "responses": { "200": { "description": "Per-category transaction breakdown" } }
                }
            },
            "/api/transactions/categories": {
                "get": {
                    "summary": "Distinct categories present in the transaction set",
                    "responses": { "200": { "description": "Array of category ids/names" } }
                }
            },
            "/api/transactions/accounts": {
                "get": {
                    "summary": "Distinct accounts present in the transaction set",
                    "responses": { "200": { "description": "Array of accounts" } }
                }
            },
            "/api/transactions/import": {
                "post": {
                    "summary": "Programmatic typed JSON import of transactions",
                    "description": "Current route for structured (non-CSV) imports by agents and scripts. When committing a preview, send every non-error row, duplicates included, in preview order: rows sharing a date, amount and account are numbered across the whole payload, so leaving out a duplicate or reordering rows can change which rows land. To decline a row marked new, leave that row out.",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "dry_run", "in": "query", "schema": { "type": "boolean", "default": false }, "description": "Preview without committing (returns TransactionImportPreview)." }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "required": ["account_id", "transactions"],
                                    "properties": {
                                        "account_id": { "type": "string" },
                                        "transactions": {
                                            "type": "array",
                                            "items": { "$ref": "#/components/schemas/ImportTransaction" }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    "responses": {
                        "200": {
                            "description": "Import summary",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/ImportResult" }
                                }
                            }
                        }
                    }
                }
            },
            "/api/transactions/{id}": {
                "patch": {
                    "summary": "Edit a transaction (category, notes, flags)",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": {
                        "200": {
                            "description": "Updated transaction",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/Transaction" }
                                }
                            }
                        }
                    }
                },
                "delete": {
                    "summary": "Hard-delete one transaction",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Transaction deleted" } }
                }
            },
            "/api/import": {
                "post": {
                    "summary": "Deprecated: programmatic typed JSON import",
                    "deprecated": true,
                    "description": "Deprecated. Use `POST /api/transactions/import` instead. This legacy route returns a `Deprecation` / `Link` header pointing at the successor.",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": {
                            "application/json": {
                                "schema": {
                                    "type": "object",
                                    "required": ["account_id", "transactions"],
                                    "properties": {
                                        "account_id": { "type": "string" },
                                        "transactions": {
                                            "type": "array",
                                            "items": { "$ref": "#/components/schemas/ImportTransaction" }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    "responses": {
                        "200": {
                            "description": "Import summary",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/ImportResult" }
                                }
                            }
                        }
                    }
                }
            },
            "/api/import/csv": {
                "post": {
                    "summary": "Upload a single CSV statement (auto-detects bank format)",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "account", "in": "query", "required": true, "schema": { "type": "string" }, "description": "Target account ID." },
                        { "name": "dry_run", "in": "query", "schema": { "type": "boolean", "default": false }, "description": "Preview without committing." }
                    ],
                    "requestBody": {
                        "required": true,
                        "content": { "multipart/form-data": { "schema": { "type": "object" } } }
                    },
                    "responses": {
                        "200": {
                            "description": "Import summary",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/ImportResult" }
                                }
                            }
                        }
                    }
                }
            },
            "/api/import/bulk": {
                "post": {
                    "summary": "Upload multiple CSV statements in one request",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": { "multipart/form-data": { "schema": { "type": "object" } } }
                    },
                    "responses": { "200": { "description": "Array of per-file ImportResult" } }
                }
            },
            "/api/parse": {
                "post": {
                    "summary": "Stage 1 parse: extract transactions from uploaded documents (PDF/CSV)",
                    "description": "Accepts a multipart upload (50 MB total, 10 MB per file). Kicks off LLM extraction; track progress via `GET /api/parse/progress/{parse_id}`. Set `hints.return_type.tax_documents` to parse payslips and P60s (PDF or image, up to 15 files, `profile_id` field required, `account_id` ignored): the response then carries a `tax_documents` object (rows, payslip-vs-P60 reconciliation, known employer names) and empty transactions, holdings and investments. Tax documents cannot be combined with another return type. Statement requests keep the 5-file cap. 400 codes added for tax documents: `invalid_return_type`, `missing_profile_id`, `profile_not_found`, `unsupported_tax_document_format`, `too_many_files`, `response_truncated`.",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": { "multipart/form-data": { "schema": { "type": "object" } } }
                    },
                    "responses": { "200": { "description": "Parse result / parse_id for progress polling" } }
                }
            },
            "/api/parse/progress/{parse_id}": {
                "get": {
                    "summary": "Poll progress of an in-flight parse",
                    "parameters": [
                        { "name": "parse_id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Parse progress snapshot" } }
                }
            },
            "/api/documents": {
                "get": {
                    "summary": "List stored source documents with orphan flag (reference_count is null unless include=refs; also available per-doc via GET /api/documents/{id})",
                    "parameters": [
                        { "name": "include", "in": "query", "schema": { "type": "string", "enum": ["refs"] },
                          "description": "Set to refs to populate reference_count for every row in one batched query." }
                    ],
                    "responses": { "200": { "description": "Array of DocumentSummary" } }
                },
                "post": {
                    "summary": "Upload one or more standalone documents (origin=manual, deduped by content hash)",
                    "security": [{ "bearerAuth": [] }],
                    "requestBody": {
                        "required": true,
                        "content": { "multipart/form-data": { "schema": { "type": "object" } } }
                    },
                    "responses": { "200": { "description": "Array of created DocumentSummary" } }
                }
            },
            "/api/documents/{id}": {
                "get": {
                    "summary": "Document metadata (with reference count and orphan flag)",
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "DocumentSummary" }, "404": { "description": "Not found" } }
                },
                "delete": {
                    "summary": "Delete a document; 409 unless ?force=true unlinks referencing rows first",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "force", "in": "query", "schema": { "type": "boolean", "default": false },
                          "description": "Strip the id from every referencing row, then delete." }
                    ],
                    "responses": {
                        "200": { "description": "DocumentDeleteResult" },
                        "404": { "description": "Not found" },
                        "409": { "description": "Referenced and force not set; body includes a references breakdown" }
                    }
                }
            },
            "/api/documents/{id}/download": {
                "get": {
                    "summary": "Stream the raw stored file bytes back as an attachment",
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "File bytes" }, "404": { "description": "Not found or missing on disk" } }
                }
            },
            "/api/budget/spending-grid": {
                "get": {
                    "summary": "Multi-month spending vs budget grid",
                    "parameters": [
                        { "name": "start", "in": "query", "schema": { "type": "string", "example": "2026-01" } },
                        { "name": "end", "in": "query", "schema": { "type": "string", "example": "2026-06" } },
                        { "name": "granularity", "in": "query", "schema": { "type": "string", "example": "month" } },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" } },
                        { "name": "accounts", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated account ids." },
                        { "name": "categories", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category ids." },
                        { "name": "category_types", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category_type values." },
                        { "name": "group_by", "in": "query", "schema": { "type": "string", "enum": ["leaf_category", "parent_category", "category_type", "account"] }, "description": "Grouping dimension (default leaf_category)." }
                    ],
                    "responses": { "200": { "description": "{ preferred_currency, rows: SpendingGridRow[] }" } }
                }
            },
            "/api/budget/cash-summary": {
                "get": {
                    "summary": "Category-type cash summary (income, spending, net savings, new cash invested, investment metrics)",
                    "parameters": [
                        { "name": "start", "in": "query", "schema": { "type": "string", "example": "2026-01-01" } },
                        { "name": "end", "in": "query", "schema": { "type": "string", "example": "2026-06-30" } },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "CashSummaryResponse" } }
                }
            },
            "/api/budget/{month}": {
                "get": {
                    "summary": "Per-month budget view (effective budget + actual spend per category)",
                    "parameters": [
                        { "name": "month", "in": "path", "required": true, "schema": { "type": "string", "example": "2026-04" } }
                    ],
                    "responses": { "200": { "description": "Budget vs actuals for the month" } }
                }
            },
            "/api/budget": {
                "post": {
                    "summary": "Set a standing monthly budget for a category",
                    "description": "Body `{ category_id, amount }`. Applies every month unless overridden.",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Standing budget set" } }
                }
            },
            "/api/budget/override": {
                "post": {
                    "summary": "Set a per-month budget override for a category",
                    "description": "Body `{ month (YYYY-MM), category_id, amount }`.",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Override set" } }
                }
            },
            "/api/holdings": {
                "get": {
                    "summary": "List holdings for an account",
                    "parameters": [
                        { "name": "account_id", "in": "query", "schema": { "type": "string" }, "description": "Single account ID." },
                        { "name": "account_ids", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated account IDs." },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile (investment accounts only)." },
                        { "name": "include_closed", "in": "query", "schema": { "type": "boolean", "default": false }, "description": "Include closed positions." }
                    ],
                    "responses": { "200": { "description": "Array of holdings" } }
                }
            },
            "/api/holdings/summary": {
                "get": {
                    "summary": "Portfolio summary: net worth, by_asset_class, by_type, by_institution",
                    "parameters": [
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." },
                        { "name": "as_of", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "Date (YYYY-MM-DD). Default: today." }
                    ],
                    "responses": { "200": { "description": "HoldingsSummaryResponse" } }
                }
            },
            "/api/holdings/history": {
                "get": {
                    "summary": "Net worth history over time (available/unavailable/total, plus period_start_wealth as the value entering the period's first day)",
                    "parameters": [
                        { "name": "start", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "granularity", "in": "query", "required": true, "schema": { "type": "string", "enum": ["monthly", "quarterly", "yearly"] }, "description": "monthly, quarterly, or yearly." },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." }
                    ],
                    "responses": { "200": { "description": "Net worth history series" } }
                }
            },
            "/api/holdings/account-history": {
                "get": {
                    "summary": "Per-account, per-holding value series over time",
                    "parameters": [
                        { "name": "account_id", "in": "query", "schema": { "type": "string" } },
                        { "name": "start", "in": "query", "schema": { "type": "string", "format": "date" } },
                        { "name": "end", "in": "query", "schema": { "type": "string", "format": "date" } },
                        { "name": "granularity", "in": "query", "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Per-holding value series" } }
                }
            },
            "/api/holdings/balances": {
                "get": {
                    "summary": "Per-account balances: holdings converted into the account currency, summed",
                    "parameters": [
                        { "name": "start", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "summary", "in": "query", "schema": { "type": "string" }, "description": "\"true\" for BalanceDelta[] instead of AccountSnapshot[]." }
                    ],
                    "responses": { "200": { "description": "Per-account balances" } }
                }
            },
            "/api/holdings/cash-flow": {
                "get": {
                    "summary": "Income/spending cash flow",
                    "parameters": [
                        { "name": "start", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "required": true, "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "granularity", "in": "query", "required": true, "schema": { "type": "string", "enum": ["monthly", "quarterly", "yearly"] }, "description": "monthly, quarterly, or yearly." },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." },
                        { "name": "exclude_category_ids", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated category IDs to exclude." }
                    ],
                    "responses": { "200": { "description": "Cash flow series" } }
                }
            },
            "/api/holdings/import": {
                "post": {
                    "summary": "Bulk import holdings",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "dry_run", "in": "query", "schema": { "type": "boolean", "default": false }, "description": "Preview without committing." }
                    ],
                    "responses": { "200": { "description": "Holdings import summary" } }
                }
            },
            "/api/holdings/{account_id}": {
                "post": {
                    "summary": "Upsert holdings for an account",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "account_id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Holdings upserted" } }
                }
            },
            "/api/holdings/{account_id}/{symbol}": {
                "get": {
                    "summary": "Value history for one holding (account + symbol)",
                    "parameters": [
                        { "name": "account_id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "symbol", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Holding value history" } }
                },
                "patch": {
                    "summary": "Update a single holding snapshot",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "account_id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "symbol", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Updated holding" } }
                },
                "delete": {
                    "summary": "Delete a holding",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "account_id", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "symbol", "in": "path", "required": true, "schema": { "type": "string" } },
                        { "name": "as_of", "in": "query", "schema": { "type": "string", "format": "date" },
                          "description": "Delete the snapshot effective on this date." },
                        { "name": "sub_account", "in": "query", "schema": { "type": "string" },
                          "description": "Sub-account label (further scoping)." }
                    ],
                    "responses": { "200": { "description": "Holding deleted" } }
                }
            },
            "/api/ingestion/checklist/{month}": {
                "get": {
                    "summary": "Ingestion checklist for a month (per-account import status)",
                    "parameters": [
                        { "name": "month", "in": "path", "required": true, "schema": { "type": "string", "example": "2026-04" } }
                    ],
                    "responses": { "200": { "description": "Checklist items" } }
                }
            },
            "/api/ingestion/checklist/{month}/{account_id}": {
                "post": {
                    "summary": "Mark an account's import complete for a month",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "month", "in": "path", "required": true, "schema": { "type": "string", "example": "2026-04" } },
                        { "name": "account_id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Checklist item updated" } }
                }
            },
            "/api/currencies": {
                "get": {
                    "summary": "List currencies and their FX rates to the preferred currency",
                    "responses": { "200": { "description": "Array of currencies" } }
                },
                "post": {
                    "summary": "Add a currency",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Created currency" } }
                }
            },
            "/api/currencies/{code}": {
                "patch": {
                    "summary": "Update a currency's rate/metadata",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "code", "in": "path", "required": true, "schema": { "type": "string", "example": "USD" } }
                    ],
                    "responses": { "200": { "description": "Updated currency" } }
                },
                "delete": {
                    "summary": "Delete a currency",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "code", "in": "path", "required": true, "schema": { "type": "string", "example": "USD" } }
                    ],
                    "responses": { "200": { "description": "Currency deleted" } }
                }
            },
            "/api/exchange-rates": {
                "get": {
                    "summary": "List date-keyed exchange rates",
                    "description": "User-owned historical FX rates. `rate` is quote units per ONE base unit, so amount_in_quote = amount_in_base * rate.",
                    "parameters": [
                        { "name": "base", "in": "query", "schema": { "type": "string", "example": "USD" } },
                        { "name": "quote", "in": "query", "schema": { "type": "string", "example": "GBP" } },
                        { "name": "start_date", "in": "query", "schema": { "type": "string", "example": "2024-04-06" },
                          "description": "Inclusive lower bound, YYYY-MM-DD." },
                        { "name": "end_date", "in": "query", "schema": { "type": "string", "example": "2025-04-05" },
                          "description": "Inclusive upper bound, YYYY-MM-DD." }
                    ],
                    "responses": { "200": { "description": "Array of exchange rates" } }
                },
                "post": {
                    "summary": "Bulk create or update exchange rates",
                    "description": "A CGT report for one tax year can need ~49 rates, so a batch is the normal case. Existing (base, quote, date) rows are overwritten. The whole batch is validated before anything is written.",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "201": { "description": "The stored rates" } }
                }
            },
            "/api/exchange-rates/{base}/{quote}/{date}": {
                "delete": {
                    "summary": "Delete one stored exchange rate",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "base", "in": "path", "required": true, "schema": { "type": "string", "example": "USD" } },
                        { "name": "quote", "in": "path", "required": true, "schema": { "type": "string", "example": "GBP" } },
                        { "name": "date", "in": "path", "required": true, "schema": { "type": "string", "example": "2024-06-03" } }
                    ],
                    "responses": { "204": { "description": "Exchange rate deleted" } }
                }
            },
            "/api/investments": {
                "get": {
                    "summary": "List investment events",
                    "parameters": [
                        { "name": "account_id", "in": "query", "schema": { "type": "string" } },
                        { "name": "symbol", "in": "query", "schema": { "type": "string" } },
                        { "name": "event_type", "in": "query", "schema": { "type": "string" },
                          "description": "Filter by event type (e.g. buy, sell, vest)." }
                    ],
                    "responses": { "200": { "description": "Array of investment events" } }
                },
                "post": {
                    "summary": "Create one investment event",
                    "description": "The time of day is not part of an event's identity. If an event with the same account, symbol, type, quantity and price already exists on that date, nothing is created and the response is 409. Genuine repeats on one day go through /api/investments/import, which numbers them.",
                    "security": [{ "bearerAuth": [] }],
                    "responses": {
                        "200": { "description": "Created investment event" },
                        "409": { "description": "investment_exists: an identical event already exists on that date, at any time of day; existing_id names it" }
                    }
                }
            },
            "/api/investments/import": {
                "post": {
                    "summary": "Bulk import investment events",
                    "description": "Send every non-error row of the /api/parse preview, duplicates included, in preview order. Events sharing a key are numbered across the whole payload, so leaving out a duplicate or reordering rows can change which events land. To decline a row marked new, leave that row out.",
                    "security": [{ "bearerAuth": [] }],
                    "responses": { "200": { "description": "Investment import summary" } }
                }
            },
            "/api/investments/history": {
                "get": {
                    "summary": "Cumulative net invested vs market value over time",
                    "parameters": [
                        { "name": "start", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "Start date (YYYY-MM-DD)." },
                        { "name": "end", "in": "query", "schema": { "type": "string", "format": "date" }, "description": "End date (YYYY-MM-DD)." },
                        { "name": "granularity", "in": "query", "schema": { "type": "string", "enum": ["monthly", "quarterly", "yearly"] } },
                        { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Filter by profile." },
                        { "name": "accounts", "in": "query", "schema": { "type": "string" }, "description": "Comma-separated account ids. Scopes both series. Omitted = all investment + ISA accounts." }
                    ],
                    "responses": { "200": { "description": "Per-period { net_invested, market_value }, null where no data. Net invested is capital contributed: a disposal removes the shares' average book cost, not the sale proceeds." } }
                }
            },
            "/api/investments/{id}": {
                "patch": {
                    "summary": "Update an investment event",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Updated investment event" } }
                },
                "delete": {
                    "summary": "Delete an investment event",
                    "security": [{ "bearerAuth": [] }],
                    "parameters": [
                        { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "responses": { "200": { "description": "Investment event deleted" } }
                }
            },
            "/api/investments/pools": {
                "get": {
                    "summary": "S104 average-cost pool snapshot per symbol",
                    "description": concat!(
                        "Returns the current S104 pool state for every symbol with a non-empty history. ",
                        "ISA and Pension accounts are excluded. ",
                        "All monetary values are in the user's preferred (base) currency.",
                    ),
                    "parameters": [
                        {
                            "name": "end_date",
                            "in": "query",
                            "schema": { "type": "string", "format": "date", "example": "2026-04-05" },
                            "description": "Replay only events up to and including this date (truncates the event ledger itself — a genuine point-in-time snapshot). Omit for the current state."
                        },
                        {
                            "name": "profile_ids",
                            "in": "query",
                            "schema": { "type": "string", "example": "personal,joint" },
                            "description": "Comma-separated profile IDs. Engine includes events from accounts whose profile_ids intersect this set. Omit for all profiles."
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Array of S104 pool states, one per symbol.",
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "array",
                                        "items": { "$ref": "#/components/schemas/S104PoolState" }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "/api/investments/capital-gains": {
                "get": {
                    "summary": "UK HMRC-compliant Capital Gains Tax report",
                    "description": concat!(
                        "Replays all investment events through HMRC's matching rules in strict order: ",
                        "same-day FIFO, 30-day Bed & Breakfast, S104 pool, then any unmatched remainder. ",
                        "ISA and Pension accounts are excluded. ",
                        "All monetary fields (per-event `proceeds` / `cost_basis` / `gain_loss`, the ",
                        "`pools`, `summary`, and `symbol_summaries`) are converted into the user's ",
                        "preferred currency via the `currencies` table; only `disposal_price` and ",
                        "`original_currency` reflect the trade's native currency. ",
                        "`start_date` and `end_date` only filter which disposals are *emitted* — unlike ",
                        "`/api/investments/pools`, the event ledger itself is never truncated here, so the ",
                        "S104 pool (and therefore the 30-day rule's ability to reach forward to a later ",
                        "acquisition) always sees the full history regardless of the window requested. ",
                        "Omitting `start_date` means \"from time zero\", which is the report equivalent of ",
                        "a point-in-time \"as at this date\" view: pass only `end_date`.",
                    ),
                    "parameters": [
                        {
                            "name": "start_date",
                            "in": "query",
                            "schema": { "type": "string", "format": "date" },
                            "description": "Only disposals on or after this date are emitted. Omit for no lower bound (\"from time zero\")."
                        },
                        {
                            "name": "end_date",
                            "in": "query",
                            "schema": { "type": "string", "format": "date" },
                            "description": "Only disposals on or before this date are emitted. Omit for no upper bound."
                        },
                        {
                            "name": "account_id",
                            "in": "query",
                            "schema": { "type": "string" },
                            "description": "Restrict fetched events to one account. Pool math remains symbol-global across all fetched accounts."
                        },
                        {
                            "name": "symbol",
                            "in": "query",
                            "schema": { "type": "string" },
                            "description": "Restrict fetched events to one symbol."
                        },
                        {
                            "name": "profile_ids",
                            "in": "query",
                            "schema": { "type": "string", "example": "personal,joint" },
                            "description": "Comma-separated profile IDs. Engine includes events from accounts whose profile_ids intersect this set. Omit for all profiles."
                        },
                        {
                            "name": "tax_year",
                            "in": "query",
                            "schema": { "type": "string", "example": "2024-25" },
                            "description": concat!(
                                "UK tax year as `YYYY-YY`. When present, the response carries a `tax` object ",
                                "computed from the statutory rates in `tax_config` and the taxpayer's figures in ",
                                "`tax_inputs`. Gains are bucketed by disposal date against the rate bands in force, ",
                                "so a 2024-25 report splits across the pre- and post-30-October rates; losses and ",
                                "the annual exempt amount are deducted from the highest-rate band first. Deliberately ",
                                "separate from `start_date`/`end_date`, which bound what is *reported*: a caller may ",
                                "report a window that is not a tax year, and tax is only defined for a whole one. ",
                                "Omit it and `tax` is absent entirely, which means \"not asked for\", never \"no tax due\"."
                            )
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Full CGT report: summary, per-symbol breakdown, realized disposals (both granular and grouped by actual sale), and final pool states. Includes a `tax` computation when `tax_year` was supplied.",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/CapitalGainsResponse" }
                                }
                            }
                        },
                        "400": {
                            "description": "Invalid date format or start_date after end_date.",
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/Error" }
                                }
                            }
                        }
                    }
                }
            }
        },
        "/api/investments/brought-forward-losses": {
            "get": {
                "summary": "Suggested brought-forward losses, derived from prior years",
                "description": concat!(
                    "A PREFILL for a field the user confirms, never a value stored on their ",
                    "behalf. The response carries the years it was built from and an ",
                    "`is_upper_bound` flag that is always true, because the figure can only ",
                    "overstate: a UK capital loss carries forward only if it was CLAIMED within ",
                    "four years of the end of the tax year it arose in, and only the excess left ",
                    "after setting it against that same year's gains carries at all — this app ",
                    "records neither the claim nor any disposal made outside it. Losses are ",
                    "netted within each year and only years that ended in a net loss contribute; ",
                    "a year that netted to a gain contributes nothing rather than cancelling out ",
                    "another year's loss. The default four-year lookback mirrors the claim window."
                ),
                "parameters": [
                    {
                        "name": "tax_year",
                        "in": "query",
                        "required": true,
                        "schema": { "type": "string", "example": "2024-25" },
                        "description": "The tax year the losses would be brought forward INTO. Only years strictly before it contribute."
                    },
                    {
                        "name": "profile_ids",
                        "in": "query",
                        "schema": { "type": "string", "example": "personal,joint" },
                        "description": "Comma-separated profile IDs; same semantics as on /api/investments/capital-gains."
                    },
                    {
                        "name": "years",
                        "in": "query",
                        "schema": { "type": "integer", "default": 4 },
                        "description": "How many prior tax years to look back over. Capped at 20."
                    }
                ],
                "responses": {
                    "200": {
                        "description": "The suggested figure, its per-year working, and the upper-bound flag.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/DerivedBroughtForwardLosses" }
                            }
                        }
                    },
                    "400": {
                        "description": "Invalid tax year, or a prior-year disposal needs an exchange rate that has not been entered.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Error" }
                            }
                        }
                    }
                }
            }
        },
        "/api/income/line-types": {
            "get": {
                "summary": "Income line-type catalogue",
                "description": "One row per line type: the source type it belongs to, its label, whether it is summed, its sign, and the self-assessment form and box it feeds. The summary and the frontend columns both come from this table.",
                "responses": {
                    "200": { "description": "The catalogue, as `{ \"items\": [LineTypeInfo] }`." }
                }
            }
        },
        "/api/income/vest-candidates": {
            "get": {
                "summary": "RSU vest candidates for a payslip",
                "description": "`vest` investment events of the source profile from 60 days before to 7 days after the record pay date (else period end), plus events already linked from the record's lines, minus events linked from other records. Each rsu_vest_value line (largest first) is suggested the subset of events whose summed value is closest to it within tolerance (the larger of 1 and 0.5% of the line): those events carry its `line_item_id`. `matched` when the suggested events of that line together are within tolerance. Empty when the record has no rsu_vest_value line.",
                "parameters": [
                    { "name": "record_id", "in": "query", "required": true, "schema": { "type": "string" }, "description": "Income record id." }
                ],
                "responses": {
                    "200": { "description": "The candidates, as `{ \"items\": [VestCandidate] }`.", "content": { "application/json": { "schema": { "type": "object", "properties": { "items": { "type": "array", "items": { "$ref": "#/components/schemas/VestCandidate" } } } } } } },
                    "400": { "description": "record_id missing.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-sources": {
            "get": {
                "summary": "List income sources",
                "description": "Sources of one profile, or of every profile when profile_id is omitted.",
                "parameters": [
                    { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one profile." }
                ],
                "responses": {
                    "200": { "description": "The sources, as `{ \"items\": [IncomeSource] }`.", "content": { "application/json": { "schema": { "type": "object", "properties": { "items": { "type": "array", "items": { "$ref": "#/components/schemas/IncomeSource" } } } } } } }
                }
            },
            "post": {
                "summary": "Create an income source",
                "security": [{ "bearerAuth": [] }],
                "description": "account_ids and expense_category_map apply to self_employment sources only. Mapped line types must be expense line types.",
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeSourcePayload" } } } },
                "responses": {
                    "201": { "description": "The created source.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeSource" } } } },
                    "400": { "description": "Unknown profile, account or category, empty name, or an invalid line type.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-sources/{id}": {
            "patch": {
                "summary": "Update an income source",
                "security": [{ "bearerAuth": [] }],
                "description": "Partial update of name, identifiers, account_ids, expense_category_map, active and notes (null clears). At least one field is required.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income source id." }
                ],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "additionalProperties": false } } } },
                "responses": {
                    "200": { "description": "The source after the update.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeSource" } } } },
                    "400": { "description": "Empty body or an invalid field.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "delete": {
                "summary": "Delete an income source",
                "security": [{ "bearerAuth": [] }],
                "description": "Refused while the source still has income records. Its checks are deleted with it.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income source id." }
                ],
                "responses": {
                    "204": { "description": "Source deleted." },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "409": { "description": "source_has_records.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-sources/{id}/year-end-adjustment": {
            "post": {
                "summary": "Create a year-end adjustment",
                "security": [{ "bearerAuth": [] }],
                "description": "Compares the source check (P60 or annual accounts) for the tax year with its summed period records and, when they differ, creates one `year_end_adjustment` record spanning the tax year whose line items are the signed differences. Negative amounts are allowed on these records only. For a self-employment source the whole expense gap is written to the `other_expenses` line, whatever the expense types in the annual accounts. To refresh a stale adjustment, delete the adjustment record and create it again.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income source id." }
                ],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "required": ["tax_year"], "properties": { "tax_year": { "type": "string", "example": "2025-26" } } } } } },
                "responses": {
                    "201": { "description": "The adjustment record.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeRecord" } } } },
                    "400": { "description": "Bad tax_year, or a source type without checks.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "409": { "description": "no_check, no_gap or adjustment_exists.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-records": {
            "get": {
                "summary": "List income records",
                "description": "Records with line items embedded, sorted by pay date then period end.",
                "parameters": [
                    { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one profile." },
                    { "name": "source_id", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one source." },
                    { "name": "tax_year", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one tax year, as `YYYY-YY`." }
                ],
                "responses": {
                    "200": { "description": "The records, as `{ \"items\": [IncomeRecord] }`.", "content": { "application/json": { "schema": { "type": "object", "properties": { "items": { "type": "array", "items": { "$ref": "#/components/schemas/IncomeRecord" } } } } } } },
                    "400": { "description": "Bad tax_year.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "post": {
                "summary": "Create an income record",
                "security": [{ "bearerAuth": [] }],
                "description": "The tax year is derived server-side. Refused: unknown source, bad dates, period_end before period_start, a non-employment period crossing a tax year, a negative amount, a line type not valid for the source type, an investment_event_ids entry that is not a vest event or is linked from two lines of one record, unknown transaction ids, an unknown currency.",
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeRecordPayload" } } } },
                "responses": {
                    "201": { "description": "The created record.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeRecord" } } } },
                    "400": { "description": "Validation failure; the error code names the rule. A body that does not deserialise (unknown basis or line type, missing field) is `invalid_body`; an unknown document id is `document_not_found`.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-records/import": {
            "post": {
                "summary": "Commit parsed payslips and P60s",
                "security": [{ "bearerAuth": [] }],
                "description": "Stage 2 of the tax-document import. Each draft finds or creates the profile's employment source by normalised name (the PAYE reference is stored when the draft has one). A payslip becomes a `period` income record with `origin = parse` (`period_end` falls back to `pay_date`, `period_start` to `period_end`; the draft's `transaction_id` is linked); a P60 becomes a `p60` income check holding its period-basis figures. Server-side duplicates (same source, tax year and period end) are skipped and counted. Rows that fail validation, or a P60 whose check already exists, are reported in `errors` by index and never fail the batch. Valid rows are written in one SQLite transaction.",
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "$ref": "#/components/schemas/TaxDocumentsImportPayload" } } } },
                "responses": {
                    "200": { "description": "Counts and per-row errors.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/TaxDocumentsImportResult" } } } },
                    "400": { "description": "Unknown profile (`profile_not_found`).", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-records/{id}": {
            "get": {
                "summary": "Get an income record",
                "description": "One record with its line items.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income record id." }
                ],
                "responses": {
                    "200": { "description": "The record.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeRecord" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "patch": {
                "summary": "Update an income record",
                "security": [{ "bearerAuth": [] }],
                "description": "Partial update. A present `line_items` array replaces every line item of the record; an absent key leaves them alone. pay_date and notes accept null to clear.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income record id." }
                ],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "additionalProperties": false } } } },
                "responses": {
                    "200": { "description": "The record after the update.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeRecord" } } } },
                    "400": { "description": "Empty body or a validation failure.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "delete": {
                "summary": "Delete an income record",
                "security": [{ "bearerAuth": [] }],
                "description": "Its line items are deleted with it.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income record id." }
                ],
                "responses": {
                    "204": { "description": "Record deleted." },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-checks": {
            "get": {
                "summary": "List income checks",
                "description": "P60s and annual accounts kept as reconciliation checks.",
                "parameters": [
                    { "name": "profile_id", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one profile." },
                    { "name": "tax_year", "in": "query", "schema": { "type": "string" }, "description": "Restrict to one tax year, as `YYYY-YY`." }
                ],
                "responses": {
                    "200": { "description": "The checks, as `{ \"items\": [IncomeCheck] }`.", "content": { "application/json": { "schema": { "type": "object", "properties": { "items": { "type": "array", "items": { "$ref": "#/components/schemas/IncomeCheck" } } } } } } },
                    "400": { "description": "Bad tax_year.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "post": {
                "summary": "Create an income check",
                "security": [{ "bearerAuth": [] }],
                "description": "One check per source, tax year and type. An employment source takes p60, a self_employment source annual_accounts.",
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "required": ["source_id", "tax_year", "check_type", "figures"], "properties": { "source_id": { "type": "string" }, "tax_year": { "type": "string", "example": "2025-26" }, "check_type": { "type": "string", "enum": ["p60", "annual_accounts"] }, "figures": { "type": "array", "items": { "type": "object" } }, "document_ids": { "type": "array", "items": { "type": "string" } }, "notes": { "type": "string" } } } } } },
                "responses": {
                    "201": { "description": "The created check.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeCheck" } } } },
                    "400": { "description": "Bad tax_year, unknown source, wrong check type, invalid figure, unknown document id (`document_not_found`), malformed body (`invalid_body`).", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "409": { "description": "check_exists.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/income-checks/{id}": {
            "patch": {
                "summary": "Update an income check",
                "security": [{ "bearerAuth": [] }],
                "description": "Partial update of figures, document_ids and notes (null clears).",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income check id." }
                ],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "additionalProperties": false } } } },
                "responses": {
                    "200": { "description": "The check after the update.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IncomeCheck" } } } },
                    "400": { "description": "Empty body or an invalid figure.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            },
            "delete": {
                "summary": "Delete an income check",
                "security": [{ "bearerAuth": [] }],
                "description": "Removes the check; summed records are untouched.",
                "parameters": [
                    { "name": "id", "in": "path", "required": true, "schema": { "type": "string" }, "description": "Income check id." }
                ],
                "responses": {
                    "204": { "description": "Check deleted." },
                    "404": { "description": "Not found.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/tax/summary/{tax_year}": {
            "get": {
                "summary": "Tax-year summary for one profile",
                "description": "Employment and self-employment per source, interest, Gift Aid and a link to the CGT report window. Only period-basis lines of summed line types are added up; checks are compared, never summed.",
                "parameters": [
                    { "name": "tax_year", "in": "path", "required": true, "schema": { "type": "string" }, "description": "UK tax year as `YYYY-YY`." },
                    { "name": "profile_id", "in": "query", "required": true, "schema": { "type": "string" }, "description": "The taxpayer profile." }
                ],
                "responses": {
                    "200": { "description": "The year's figures.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/TaxYearSummary" } } } },
                    "400": { "description": "tax_year is not in YYYY-YY form, or profile_id is missing (missing_profile_id) or unknown.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/tax/liability/{tax_year}": {
            "get": {
                "summary": "UK tax liability for one profile and tax year",
                "description": concat!(
                    "Computes the whole bill: income tax, Class 4 NIC and CGT, less tax already paid, with ",
                    "every step of the working. Rates and allowances come from the year's `income` entries in ",
                    "`/api/tax-config`; a year missing any of them is refused with `tax_config_incomplete`. ",
                    "PAYE comes from the payslip records (a P60 that disagrees adds a warning, not a figure). ",
                    "The CGT headroom is derived from the income here rather than read from `/api/tax-inputs`. ",
                    "Student loan deductions and payments on account are shown for information."
                ),
                "parameters": [
                    { "name": "tax_year", "in": "path", "required": true, "schema": { "type": "string" }, "description": "UK tax year as `YYYY-YY`." },
                    { "name": "profile_id", "in": "query", "required": true, "schema": { "type": "string" }, "description": "The taxpayer profile." }
                ],
                "responses": {
                    "200": { "description": "The computed liability.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/TaxLiability" } } } },
                    "400": { "description": "tax_year is not in YYYY-YY form (invalid_tax_year), profile_id is missing (missing_profile_id) or unknown (profile_not_found), or the year has no complete income tax parameters (tax_config_incomplete).", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/tax-config": {
            "get": {
                "summary": "Statutory tax configuration (CGT annual exempt amounts and rate bands, income tax parameters)",
                "description": concat!(
                    "The law: identical for every UK user and changed only by a Budget. Served separately ",
                    "from `/api/tax-inputs` (the taxpayer's own situation) for that reason — reseeding ",
                    "statutory values must never touch a user's figures. Seeded with HMRC-verified values ",
                    "on startup, and an entry edited through PUT is never overwritten by a later restart. ",
                    "A tax year normally carries one `rate` entry per `rate_kind`; 2024-25 carries two of ",
                    "each, because the Autumn Budget 2024 raised CGT on shares from 10%/20% to 18%/24% for ",
                    "disposals on or after 30 October 2024. That is modelled as ordinary rows with adjacent ",
                    "inclusive date ranges, not a special case, so a future Budget needs a row rather than ",
                    "a code change. `rate` is a decimal fraction: 24% is 0.24. Entries of `kind` `income` ",
                    "carry the income tax and National Insurance parameters the tax liability reads, one ",
                    "entry per key per year, with the key in `rate_kind` and the value in `amount` or `rate`. ",
                    "Entries of `kind` `pension` carry the annual allowance parameters the pension report ",
                    "reads, the same way; the PUT refuses them (seeded law, not user-editable)."
                ),
                "parameters": [
                    {
                        "name": "tax_year",
                        "in": "query",
                        "schema": { "type": "string", "example": "2024-25" },
                        "description": "Restrict to one tax year, as `YYYY-YY`. Omit for every year held."
                    }
                ],
                "responses": {
                    "200": {
                        "description": "The statutory entries, as `{ \"entries\": [...] }`.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/TaxConfigEntry" }
                            }
                        }
                    },
                    "400": {
                        "description": "tax_year is not in YYYY-YY form.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Error" }
                            }
                        }
                    }
                }
            },
            "put": {
                "summary": "Replace the statutory configuration for one tax year",
                "description": concat!(
                    "Replaces the entries of each family present in the payload for the named year rather ",
                    "than merging into it. There are two families: CGT (`aea` and `rate`) and income tax ",
                    "(`income`); a payload carrying one family leaves the other untouched. The `pension` ",
                    "entries (the annual allowance parameters the pension report reads) are seeded law, ",
                    "cannot be sent through this PUT, and are never removed by a CGT or income payload: ",
                    "only an empty `entries` list clears the whole year, until the next restart reseeds it. ",
                    "The entries of a family are a set that must tile the year: a partial update could ",
                    "leave a gap between two rate bands, and a disposal falling in that gap would have no ",
                    "rate to be charged at. Rates are validated as fractions between 0 and 1, so sending ",
                    "24 instead of 0.24 is rejected rather than computing a bill 100x too large."
                ),
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": { "$ref": "#/components/schemas/PutTaxConfigPayload" }
                        }
                    }
                },
                "responses": {
                    "200": {
                        "description": "Written, as `{ \"tax_year\": ..., \"written\": n }`."
                    },
                    "400": {
                        "description": "Invalid tax year, kind, rate_kind, rate range, date or validity range.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Error" }
                            }
                        }
                    }
                }
            }
        },
        "/api/tax-inputs/{profile_id}/{tax_year}": {
            "get": {
                "summary": "One taxpayer's own figures for a tax year",
                "description": concat!(
                    "Nothing here is statutory and nothing here is derivable from the ledger — it is what ",
                    "the taxpayer brings to the computation. A profile-year that has never been given inputs ",
                    "returns the documented defaults rather than 404 (no brought-forward losses, no ",
                    "basic-rate headroom, AEA claimed); each is a real position rather than a placeholder, ",
                    "so the computation has no unconfigured branch. `allowable_income_remaining` is unused ",
                    "headroom in the basic-rate *income* band: gains within it are charged at the basic CGT ",
                    "rate and the excess at the higher rate. It cannot be derived (this app does not see ",
                    "PAYE income), so it defaults to 0, meaning every gain is charged at the higher rate — ",
                    "the safe direction, since over-estimating does not produce a surprise bill."
                ),
                "parameters": [
                    {
                        "name": "profile_id",
                        "in": "path",
                        "required": true,
                        "schema": { "type": "string" },
                        "description": "Profile slug."
                    },
                    {
                        "name": "tax_year",
                        "in": "path",
                        "required": true,
                        "schema": { "type": "string", "example": "2024-25" },
                        "description": "UK tax year as `YYYY-YY`."
                    }
                ],
                "responses": {
                    "200": {
                        "description": "The taxpayer's figures for that year.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/TaxInputs" }
                            }
                        }
                    },
                    "400": {
                        "description": "Invalid profile id or tax year.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Error" }
                            }
                        }
                    }
                }
            },
            "put": {
                "summary": "Set one taxpayer's figures for a tax year",
                "description": concat!(
                    "Every field is optional and an absent key leaves the stored value alone, so a request ",
                    "that only toggles the AEA will not silently zero the brought-forward losses and change ",
                    "the tax due without saying so. `tax_deducted_at_source` (tax withheld on interest or ",
                    "other income) and `payments_on_account_paid` are user-entered and reduce the balance in ",
                    "the tax liability. `earlier_years_underpaid_in_code` (the SA100 \"Underpaid tax for ",
                    "earlier years included in your tax code\") is user-entered too: it is the part of this ",
                    "year's PAYE collected for earlier years, so it is taken off the PAYE credited and ",
                    "raises the balance by the same amount. `brought_forward_losses` is user-entered, never computed: ",
                    "a derived figure may be offered as a prefill, but it can only ever overstate, because a ",
                    "UK capital loss carries forward only if it was claimed within four years of the end of ",
                    "the year it arose and only the excess after that year's own gains carries at all — ",
                    "neither fact being visible in the ledger."
                ),
                "parameters": [
                    {
                        "name": "profile_id",
                        "in": "path",
                        "required": true,
                        "schema": { "type": "string" },
                        "description": "Profile slug."
                    },
                    {
                        "name": "tax_year",
                        "in": "path",
                        "required": true,
                        "schema": { "type": "string", "example": "2024-25" },
                        "description": "UK tax year as `YYYY-YY`."
                    }
                ],
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": { "$ref": "#/components/schemas/PutTaxInputsPayload" }
                        }
                    }
                },
                "responses": {
                    "200": {
                        "description": "The stored figures after the update.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/TaxInputs" }
                            }
                        }
                    },
                    "400": {
                        "description": "Invalid profile id or tax year, unknown profile, or a negative amount.",
                        "content": {
                            "application/json": {
                                "schema": { "$ref": "#/components/schemas/Error" }
                            }
                        }
                    }
                }
            }
        },
        "/api/pension/report": {
            "get": {
                "summary": "Pension annual allowance report for one profile",
                "description": concat!(
                    "The tapered annual allowance position per tax year: the standard allowance, the taper ",
                    "working (threshold and adjusted income, the reduction, the tapered allowance), the money ",
                    "into the pension accounts for the year split into employee and employer and listed month ",
                    "by month, the unused allowance and the carry-forward from the previous three years, plus ",
                    "what is free to contribute now, the excluded transfer-ins and the pot. A complete income ",
                    "override at `PUT /api/pension/inputs` wins for the year, so the taper can be corrected ",
                    "for partial, wrong or year-to-date payslips; otherwise income comes from the liability ",
                    "computation, but only when the year has employment or self-employment income; otherwise ",
                    "the year is reported not assessed with the reason named in a warning, never as a silent ",
                    "zero taper. A year without pension parameters shows nulls and a warning instead of ",
                    "failing the request. England, Wales and Northern Ireland rules; the excess-contribution ",
                    "charge is not computed."
                ),
                "parameters": [
                    { "name": "profile_id", "in": "query", "required": true, "schema": { "type": "string" }, "description": "The profile whose pension position to report." }
                ],
                "responses": {
                    "200": { "description": "The report.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/PensionReport" } } } },
                    "400": { "description": "profile_id is missing (missing_profile_id) or unknown (profile_not_found).", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "/api/pension/inputs": {
            "put": {
                "summary": "Store a profile's pension income overrides for one tax year",
                "description": concat!(
                    "The income override the taper uses when both figures are set: it takes precedence over ",
                    "the liability computation, so the taper can be corrected for partial, wrong or ",
                    "year-to-date payslips. The body replaces the stored row, so a field that is absent or ",
                    "null is stored as NULL (no override). An override with only one figure set is not ",
                    "complete: it is ignored and the liability computation, or the not-assessed fallback, ",
                    "applies."
                ),
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": { "$ref": "#/components/schemas/PutPensionInputsPayload" }
                        }
                    }
                },
                "responses": {
                    "200": { "description": "The stored overrides.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/PensionInputs" } } } },
                    "400": { "description": "Invalid profile id or tax year, unknown profile, or a negative amount.", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
                }
            }
        },
        "x-fynance": {
            "categories": categories_json(),
            "category_sources": {
                "rule": "Assigned by a regex rule in config/rules.yaml during CSV import.",
                "agent": "Assigned by an external AI agent pushing via /api/import.",
                "manual": "Set by the end user through the UI or CLI."
            }
        }
    });
    Ok(Json(spec))
}
