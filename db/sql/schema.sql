-- fynance database schema.
-- This file is executed once at Db::open() time via execute_batch. Every
-- statement is idempotent (IF NOT EXISTS) so it can run safely on every
-- startup. Any breaking change here will need a proper migration step.

-- ── transactions ──────────────────────────────────────────────────────────
-- One row per imported bank transaction. Money is stored as TEXT (Decimal
-- as string) to avoid floating-point error. Positive = credit, negative =
-- debit. Every row carries a stable SHA-256 fingerprint so that repeat
-- imports of overlapping statements are idempotent.
CREATE TABLE IF NOT EXISTS transactions (
    id                   TEXT PRIMARY KEY,
    date                 TEXT NOT NULL,
    description          TEXT NOT NULL,
    normalized           TEXT NOT NULL,
    amount               TEXT NOT NULL,
    currency             TEXT NOT NULL DEFAULT 'GBP',
    account_id           TEXT NOT NULL,
    category             TEXT,
    category_id          TEXT,
    category_source      TEXT,
    confidence           REAL,
    notes                TEXT,
    is_recurring         INTEGER NOT NULL DEFAULT 0,
    exclude_from_summary INTEGER NOT NULL DEFAULT 0,
    fingerprint          TEXT NOT NULL UNIQUE,
    fitid                TEXT,
    source_document_ids  TEXT NOT NULL DEFAULT '[]',  -- JSON array of documents.id; provenance back to source files
    created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    FOREIGN KEY (category_id) REFERENCES categories(id)
);

CREATE INDEX IF NOT EXISTS idx_tx_date        ON transactions(date);
CREATE INDEX IF NOT EXISTS idx_tx_account     ON transactions(account_id);
CREATE INDEX IF NOT EXISTS idx_tx_category    ON transactions(category);
CREATE INDEX IF NOT EXISTS idx_tx_category_id ON transactions(category_id);
CREATE INDEX IF NOT EXISTS idx_tx_month       ON transactions(substr(date, 1, 7));
CREATE INDEX IF NOT EXISTS idx_tx_exclude_summary ON transactions(exclude_from_summary);

-- ── categories ───────────────────────────────────────────────────────────
-- Hierarchical category taxonomy. Parent categories (parent_id IS NULL)
-- exist for grouping; only leaf children are assignable to transactions.
-- Max depth: 2 (parent + child). Seeded from categories.yaml on first startup.
CREATE TABLE IF NOT EXISTS categories (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL UNIQUE,
    parent_id     TEXT,
    display_order INTEGER DEFAULT 0,
    is_active     INTEGER NOT NULL DEFAULT 1,
    description   TEXT,
    -- Semantic classification (CategoryType): spending | income_taxable |
    -- income_non_taxable | interest_taxable | interest_non_taxable |
    -- internal_transfer | donation_taxable | donation_non_taxable.
    category_type TEXT NOT NULL DEFAULT 'spending',
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    FOREIGN KEY (parent_id) REFERENCES categories(id)
);

CREATE INDEX IF NOT EXISTS idx_categories_parent_id ON categories(parent_id);
CREATE INDEX IF NOT EXISTS idx_categories_active ON categories(is_active);

-- ── import_log ────────────────────────────────────────────────────────────
-- Append-only audit trail of every file / payload ingested. Used by the
-- stats command and, later, the UI, to show ingestion history.
CREATE TABLE IF NOT EXISTS import_log (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    filename              TEXT NOT NULL,
    account_id            TEXT NOT NULL,
    rows_total            INTEGER NOT NULL,
    rows_inserted         INTEGER NOT NULL,
    rows_duplicate        INTEGER NOT NULL,
    source                TEXT NOT NULL DEFAULT 'csv',
    detected_bank         TEXT,
    detection_confidence  REAL,
    imported_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- ── accounts ──────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS accounts (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    institution     TEXT NOT NULL,
    type            TEXT NOT NULL,   -- 'checking' | 'savings' | 'emergency_fund' | 'investment' | 'investment_isa' | 'credit' | 'pension' | 'property'
    currency        TEXT NOT NULL DEFAULT 'GBP',
    is_active       INTEGER NOT NULL DEFAULT 1,
    notes           TEXT,
    profile_ids     TEXT NOT NULL DEFAULT '[]'
);

-- ── budgets ───────────────────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS budgets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    month       TEXT NOT NULL,
    category    TEXT,
    category_id TEXT,
    amount      TEXT NOT NULL,
    UNIQUE(month, category_id),
    FOREIGN KEY (category_id) REFERENCES categories(id)
);

CREATE INDEX IF NOT EXISTS idx_budget_month ON budgets(month);

-- ── holdings ──────────────────────────────────────────────────────────────
-- Per-symbol detail within investment accounts. Also stores cash balances as
-- rows with symbol='_CASH' and holding_type='cash'. Carries forward by date.
CREATE TABLE IF NOT EXISTS holdings (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      TEXT NOT NULL,
    symbol          TEXT NOT NULL,
    name            TEXT NOT NULL,
    holding_type    TEXT NOT NULL DEFAULT 'stock',  -- 'stock' | 'etf' | 'fund' | 'bond' | 'crypto' | 'cash' | 'property' | 'debt'
    quantity        TEXT NOT NULL,
    price_per_unit  TEXT,
    value           TEXT NOT NULL,
    currency        TEXT NOT NULL DEFAULT 'GBP',
    as_of           TEXT NOT NULL,
    short_name      TEXT,
    sub_account     TEXT,
    is_closed       INTEGER NOT NULL DEFAULT 0,
    source_document_ids TEXT NOT NULL DEFAULT '[]',  -- JSON array of documents.id
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_holdings_identity
    ON holdings(account_id, symbol, COALESCE(sub_account, ''), as_of);
CREATE INDEX IF NOT EXISTS idx_holdings_account   ON holdings(account_id);
CREATE INDEX IF NOT EXISTS idx_holdings_as_of     ON holdings(as_of);
CREATE INDEX IF NOT EXISTS idx_holdings_symbol    ON holdings(symbol);
CREATE INDEX IF NOT EXISTS idx_holdings_is_closed ON holdings(is_closed);

-- ── investments ───────────────────────────────────────────────────────────
-- Immutable ledger of share acquisition and disposal events. One row per
-- event (vest, buy, sell, withhold, transfer, split). Never updated or deleted.
-- ISA accounts (type = 'investment_isa') are excluded from CGT calculations
-- but events are still stored here for record-keeping. S104 pool state and
-- CGT disposals are computed on the fly from this table — no separate cache tables.
-- GBP conversion for HMRC is computed at query time using historic FX rates:
-- proceeds use the disposal-date rate, costs use the acquisition-date rate.
CREATE TABLE IF NOT EXISTS investments (
    id               TEXT PRIMARY KEY,       -- UUID v4
    account_id       TEXT NOT NULL,
    event_type       TEXT NOT NULL,    -- 'vest' | 'buy' | 'sell' | 'transfer' | 'withhold' | 'split'
    symbol           TEXT NOT NULL,    -- ticker or ISIN (e.g. 'AAPL', 'VWRL'); name derived from holdings at query time
    date             TEXT NOT NULL,    -- ISO 8601 datetime (YYYY-MM-DDTHH:MM:SS); date-only imports use T00:00:00
    quantity         TEXT NOT NULL,    -- Decimal as TEXT (shares/units)
    price_per_share  TEXT NOT NULL,    -- Decimal as TEXT, in native currency
    fee              TEXT,             -- Decimal as TEXT; broker commission + stamp duty; currency given by fee_currency; NULL for splits/transfers
    currency         TEXT NOT NULL,    -- native currency of the price (e.g. 'USD', 'GBP')
    fee_currency     TEXT,             -- ISO 4217 currency of the fee; may differ from currency (e.g. USD-priced trade, GBP commission); NULL means same as currency / no fee
    notes            TEXT,
    fingerprint      TEXT NOT NULL UNIQUE,
    source_document_ids TEXT NOT NULL DEFAULT '[]',  -- JSON array of documents.id
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

CREATE INDEX IF NOT EXISTS idx_investments_account ON investments(account_id);
CREATE INDEX IF NOT EXISTS idx_investments_symbol  ON investments(symbol);
CREATE INDEX IF NOT EXISTS idx_investments_date    ON investments(date);

-- ── ingestion_checklist ──────────────────────────────────────────────────
CREATE TABLE IF NOT EXISTS ingestion_checklist (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    month           TEXT NOT NULL,
    account_id      TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'pending',
    completed_at    TEXT,
    notes           TEXT,
    UNIQUE(month, account_id),
    FOREIGN KEY (account_id) REFERENCES accounts(id)
);

CREATE INDEX IF NOT EXISTS idx_checklist_month ON ingestion_checklist(month);

-- ── api_tokens ────────────────────────────────────────────────────────────
-- Bearer tokens used by scripts and external agents. We only store the
-- SHA-256 hash; the raw token is shown to the user exactly once at creation.
CREATE TABLE IF NOT EXISTS api_tokens (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE,
    token_hash  TEXT NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    last_used   TEXT,
    is_active   INTEGER NOT NULL DEFAULT 1
);

-- ── profiles ──────────────────────────────────────────────────────────────────
-- Represent people in a multi-person household. Accounts reference profiles
-- via the `profile_ids` JSON array column. Never auto-seeded: a fresh database
-- has zero profiles until one is created via the API/CLI (this is what lets a
-- deleted profile stay deleted across restarts).
-- See docs/plans/archive/12_frontend_backend_consolidation.md §Profile Semantics.
-- `utr` is the HMRC Unique Taxpayer Reference (10 digits). Nullable: it is only
-- needed to produce a filing-grade CGT report, and it is per-taxpayer rather
-- than per-household, which is why it hangs off profiles — the two profiles
-- file separately and CGT reports already scope by profile.
-- `spouse_id` links spouses or civil partners (always both ways), so the CGT
-- engine moves shares transferred between them at no gain, no loss (TCGA s58)
-- rather than as a gift at market value.
CREATE TABLE IF NOT EXISTS profiles (
    id        TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    utr       TEXT,
    spouse_id TEXT
);

-- ── standing_budgets ──────────────────────────────────────────────────────────
-- One standing monthly target per category. Applies to every month unless
-- a budget_overrides row exists for that (month, category_id) pair.
CREATE TABLE IF NOT EXISTS standing_budgets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    category    TEXT,
    category_id TEXT,
    amount      TEXT NOT NULL,
    UNIQUE(category_id),
    FOREIGN KEY (category_id) REFERENCES categories(id)
);

-- ── budget_overrides ──────────────────────────────────────────────────────────
-- Per-month overrides on top of standing budgets (e.g. higher food budget
-- in December). COALESCE(override.amount, standing.amount) is the effective value.
CREATE TABLE IF NOT EXISTS budget_overrides (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    month       TEXT NOT NULL,
    category    TEXT,
    category_id TEXT,
    amount      TEXT NOT NULL,
    UNIQUE(month, category_id),
    FOREIGN KEY (category_id) REFERENCES categories(id)
);

-- ── documents ─────────────────────────────────────────────────────────────
-- First-class store for every uploaded source file. The bytes live on disk in
-- a `documents/` subdirectory beside the DB; this table holds the metadata and
-- the path. `content_hash` is unique so re-uploading or re-parsing the same
-- bytes reuses the existing row instead of creating a duplicate (the main
-- defence against orphaned files piling up across a session). Provenance back
-- to individual rows lives in the `source_document_ids` JSON array on
-- transactions / holdings / investments, not here.
CREATE TABLE IF NOT EXISTS documents (
    id           TEXT PRIMARY KEY,              -- UUID v4
    filename     TEXT NOT NULL,                 -- original uploaded filename
    file_path    TEXT NOT NULL,                 -- absolute path on disk
    mime_type    TEXT NOT NULL,                 -- e.g. text/csv, application/pdf, image/png
    size_bytes   INTEGER NOT NULL,
    content_hash TEXT NOT NULL,                 -- sha256 of the bytes, for dedup
    origin       TEXT NOT NULL DEFAULT 'parse', -- 'parse' | 'manual' (informational only)
    account_id   TEXT,                          -- best-effort link to the import account; nullable
    uploaded_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_documents_hash ON documents(content_hash);
CREATE INDEX IF NOT EXISTS idx_documents_account ON documents(account_id);

-- ── currencies ────────────────────────────────────────────────────────────
-- App-level list of supported currencies. Code is the PK (ISO 4217).
-- Exactly one row has is_preferred=1 at all times.
-- Constraints enforced at application layer.
CREATE TABLE IF NOT EXISTS currencies (
    code            TEXT PRIMARY KEY,                -- ISO 4217, e.g. 'GBP', 'NGN'
    is_preferred    INTEGER NOT NULL DEFAULT 0,      -- 1 for preferred, 0 for others
    fx_rate         TEXT NOT NULL,                   -- Decimal string. '1' for preferred.
    updated_at      TEXT                             -- nullable: NULL for preferred row
);

-- ── exchange_rates ────────────────────────────────────────────────────────
-- Date-keyed FX rates, used by the CGT engine to convert each leg of a
-- disposal at its own date's rate (HMRC requires the acquisition cost at the
-- acquisition-date rate and the proceeds at the disposal-date rate; converting
-- the resulting gain is explicitly not allowed).
--
-- RATE DIRECTION — the single most important thing about this table:
--   `rate` is the number of `quote` units you get for ONE `base` unit, i.e.
--       amount_in_quote = amount_in_base * rate
--   So a row (base='USD', quote='GBP', rate='0.7862') means $1 = £0.7862, and
--   converting $100 to GBP is 100 * 0.7862 = £78.62.
--   This matches the direction of `currencies.fx_rate`, which is likewise a
--   multiplier onto the preferred currency — the two never disagree about
--   which way round a rate points. An inverted rate produces plausible-looking
--   but wrong tax numbers, which is the exact failure this table exists to
--   prevent, hence spelling it out here rather than in a commit message.
--
-- These rates are USER-OWNED. Nothing auto-fetches or interpolates them: HMRC
-- mandates no particular rate source, only that the chosen basis is applied
-- consistently, and the main use case is reproducing the rates a previously
-- filed return was computed with. A missing rate is therefore a prompt to the
-- user, never a silent fallback — so weekends and bank holidays need no gap
-- policy.
--
-- `source` records provenance so a generated report can show which rate was
-- used and where it came from: 'user' (typed in) or 'suggested' (pre-filled by
-- a provider and then accepted by the user — the stored value is always what
-- the user committed).
CREATE TABLE IF NOT EXISTS exchange_rates (
    base       TEXT NOT NULL,                        -- currency being converted FROM, e.g. 'USD'
    quote      TEXT NOT NULL,                        -- currency being converted TO, e.g. 'GBP'
    date       TEXT NOT NULL,                        -- YYYY-MM-DD, the date the rate applies to
    rate       TEXT NOT NULL,                        -- Decimal string; quote units per 1 base unit
    source     TEXT NOT NULL DEFAULT 'user',         -- 'user' | 'suggested'
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (base, quote, date)
);

CREATE INDEX IF NOT EXISTS idx_exchange_rates_date ON exchange_rates(date);

-- ── tax_config ────────────────────────────────────────────────────────────
-- UK statutory tax parameters: THE LAW. Identical for every user of this app
-- and changed only by a Budget, never by a user's circumstances.
--
-- This is deliberately a SEPARATE table from `tax_inputs` (the user's own
-- situation). The split is what makes a Budget change safe: reseeding
-- statutory values must never touch a user's brought-forward losses, and
-- editing those losses must never rewrite the law. A single merged table
-- could do neither safely, because there would be no way to reseed one half
-- without either clobbering the other or hand-picking columns.
--
-- Seeded with the verified HMRC values on every open (INSERT OR IGNORE, so a
-- user edit is never overwritten by a later startup), and overridable through
-- PUT /api/tax-config.
--
-- Four `kind`s share the table because all are per-tax-year statutory scalars:
--   'aea'  — the Annual Exempt Amount. Exactly one row per tax year.
--            `rate` is NULL; `amount` is the allowance in the base currency.
--   'rate' — a capital gains rate band on SHARES, in force over a date range
--            within the tax year. `amount` is NULL; `rate` is a decimal
--            fraction (0.24, not 24).
--
-- A tax year normally has ONE 'rate' row. 2024-25 has TWO, because the Autumn
-- Budget 2024 raised the rates mid-year on 30 Oct 2024. That is the entire
-- mechanism for the mid-year split: it is two ordinary rows, not a special
-- case in the engine. `valid_from`/`valid_to` are inclusive YYYY-MM-DD bounds
-- and must tile the tax year without gaps or overlaps.
--
--   'income' — an income tax or National Insurance parameter used by the tax
--            liability computation (plan 32). `rate_kind` carries the
--            parameter key (e.g. 'personal_allowance'); `valid_from`/`valid_to`
--            span the whole tax year; `amount` or `rate` is set according to
--            the key. The key catalogue lives in `backend/src/liability/params.rs`.
--   'pension': an annual allowance parameter used by the pension report
--            (plan 33). `rate_kind` carries the parameter key (e.g.
--            'pension_annual_allowance'); `valid_from`/`valid_to` span the
--            whole tax year; `amount` or `rate` is set according to the key.
--            The key catalogue lives in `backend/src/pension/params.rs`.
--
-- For kind='rate', `rate_kind` distinguishes the basic-rate band from the higher/additional
-- band for the same period, since which one applies depends on how much of
-- the taxpayer's basic-rate income band is unused (`tax_inputs
-- .allowable_income_remaining`), which is user data and so lives elsewhere.
CREATE TABLE IF NOT EXISTS tax_config (
    tax_year    TEXT NOT NULL,               -- 'YYYY-YY', e.g. '2024-25'
    kind        TEXT NOT NULL,               -- 'aea' | 'rate' | 'income' | 'pension'
    rate_kind   TEXT NOT NULL DEFAULT '',    -- 'basic' | 'higher' for kind='rate'; parameter key for kind='income' or 'pension'; '' for 'aea'
    valid_from  TEXT NOT NULL,               -- inclusive YYYY-MM-DD
    valid_to    TEXT NOT NULL,               -- inclusive YYYY-MM-DD
    amount      TEXT,                        -- Decimal string; set for kind='aea'
    rate        TEXT,                        -- Decimal fraction string; set for kind='rate'
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (tax_year, kind, rate_kind, valid_from)
);

-- ── tax_inputs ────────────────────────────────────────────────────────────
-- THE USER'S SITUATION, per profile per tax year. Nothing here is statutory
-- and nothing here can be derived from the law: it is what the taxpayer
-- brings to the computation. Kept apart from `tax_config` for the reason
-- spelled out there.
--
-- `brought_forward_losses` is entered by the user, NOT computed. The backend
-- can *derive* a prefill from prior-year reports (see
-- Db::derive_brought_forward_losses) but that derivation is only ever a
-- suggestion shown on the pre-flight screen, because UK losses carry forward
-- only if CLAIMED within four years of the end of the tax year they arose in,
-- and only the excess remaining after that year's own gains carries at all.
-- A naive sum of past losses therefore OVERSTATES, so the stored value is
-- always the figure the user committed.
--
-- `allowable_income_remaining` is the unused headroom in the taxpayer's
-- basic-rate INCOME tax band. Gains falling within it are charged at the
-- basic CGT rate and the excess at the higher rate. It cannot be derived:
-- this app does not know the user's PAYE income. 0 (the default) means no
-- headroom, so every gain is charged at the higher rate.
--
-- `aea_claimed` exists so a user can model not claiming the allowance. The
-- AEA is not compulsory and there are years where it is better not to use it.
CREATE TABLE IF NOT EXISTS tax_inputs (
    profile_id                 TEXT NOT NULL REFERENCES profiles(id),
    tax_year                   TEXT NOT NULL,             -- 'YYYY-YY', e.g. '2024-25'
    brought_forward_losses     TEXT NOT NULL DEFAULT '0', -- Decimal string, >= 0
    allowable_income_remaining TEXT NOT NULL DEFAULT '0', -- Decimal string, >= 0
    aea_claimed                INTEGER NOT NULL DEFAULT 1,-- 1 = claim the AEA, 0 = do not
    tax_deducted_at_source     TEXT NOT NULL DEFAULT '0', -- Decimal string, >= 0; tax withheld on interest or other income
    payments_on_account_paid   TEXT NOT NULL DEFAULT '0', -- Decimal string, >= 0; payments on account already made
    earlier_years_underpaid_in_code TEXT NOT NULL DEFAULT '0', -- Decimal string, >= 0; PAYE collected for earlier years through the tax code
    updated_at                 TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (profile_id, tax_year)
);

-- Statutory seed. Runs on every open (schema.sql is applied with execute_batch
-- at Db::open), so a new database is usable immediately and an existing one
-- picks up a newly-legislated year on the next start. INSERT OR IGNORE means a
-- row the user has since edited through PUT /api/tax-config is never silently
-- reverted to the statutory default by a later restart.
--
-- Values are HMRC-verified. Rates are for SHARES and are decimal fractions.
-- 2024-25 carries two 'rate' pairs because the Autumn Budget 2024 raised CGT
-- on shares from 10%/20% to 18%/24% for disposals made on or after
-- 30 October 2024; the ranges are inclusive and tile the tax year exactly.
INSERT OR IGNORE INTO tax_config (tax_year, kind, rate_kind, valid_from, valid_to, amount, rate) VALUES
    ('2023-24', 'aea',  '',       '2023-04-06', '2024-04-05', '6000', NULL),
    ('2024-25', 'aea',  '',       '2024-04-06', '2025-04-05', '3000', NULL),
    ('2025-26', 'aea',  '',       '2025-04-06', '2026-04-05', '3000', NULL),
    ('2026-27', 'aea',  '',       '2026-04-06', '2027-04-05', '3000', NULL),

    ('2023-24', 'rate', 'basic',  '2023-04-06', '2024-04-05', NULL, '0.10'),
    ('2023-24', 'rate', 'higher', '2023-04-06', '2024-04-05', NULL, '0.20'),

    ('2024-25', 'rate', 'basic',  '2024-04-06', '2024-10-29', NULL, '0.10'),
    ('2024-25', 'rate', 'higher', '2024-04-06', '2024-10-29', NULL, '0.20'),
    ('2024-25', 'rate', 'basic',  '2024-10-30', '2025-04-05', NULL, '0.18'),
    ('2024-25', 'rate', 'higher', '2024-10-30', '2025-04-05', NULL, '0.24'),

    ('2025-26', 'rate', 'basic',  '2025-04-06', '2026-04-05', NULL, '0.18'),
    ('2025-26', 'rate', 'higher', '2025-04-06', '2026-04-05', NULL, '0.24'),

    ('2026-27', 'rate', 'basic',  '2026-04-06', '2027-04-05', NULL, '0.18'),
    ('2026-27', 'rate', 'higher', '2026-04-06', '2027-04-05', NULL, '0.24');

-- Income tax and National Insurance parameters (plan 32), England, Wales and
-- Northern Ireland rates. Sources: GOV.UK "Income Tax rates and allowances:
-- current and past", "Rates and allowances: National Insurance contributions",
-- Budget "Annex A: rates and allowances" (2026-27 dividend rates and PSA), and
-- the payments-on-account rules ("Understand your Self Assessment tax bill").
-- 2027-28 is not seeded: its savings rates change and are added when the year
-- starts.
INSERT OR IGNORE INTO tax_config (tax_year, kind, rate_kind, valid_from, valid_to, amount, rate) VALUES
    ('2023-24', 'income', 'personal_allowance', '2023-04-06', '2024-04-05', '12570', NULL),
    ('2023-24', 'income', 'pa_taper_threshold', '2023-04-06', '2024-04-05', '100000', NULL),
    ('2023-24', 'income', 'pa_taper_rate', '2023-04-06', '2024-04-05', NULL, '0.5'),
    ('2023-24', 'income', 'basic_rate_limit', '2023-04-06', '2024-04-05', '37700', NULL),
    ('2023-24', 'income', 'higher_rate_limit', '2023-04-06', '2024-04-05', '125140', NULL),
    ('2023-24', 'income', 'basic_rate', '2023-04-06', '2024-04-05', NULL, '0.20'),
    ('2023-24', 'income', 'higher_rate', '2023-04-06', '2024-04-05', NULL, '0.40'),
    ('2023-24', 'income', 'additional_rate', '2023-04-06', '2024-04-05', NULL, '0.45'),
    ('2023-24', 'income', 'savings_starting_rate_limit', '2023-04-06', '2024-04-05', '5000', NULL),
    ('2023-24', 'income', 'savings_starting_rate', '2023-04-06', '2024-04-05', NULL, '0'),
    ('2023-24', 'income', 'savings_basic_rate', '2023-04-06', '2024-04-05', NULL, '0.20'),
    ('2023-24', 'income', 'savings_higher_rate', '2023-04-06', '2024-04-05', NULL, '0.40'),
    ('2023-24', 'income', 'savings_additional_rate', '2023-04-06', '2024-04-05', NULL, '0.45'),
    ('2023-24', 'income', 'psa_basic', '2023-04-06', '2024-04-05', '1000', NULL),
    ('2023-24', 'income', 'psa_higher', '2023-04-06', '2024-04-05', '500', NULL),
    ('2023-24', 'income', 'psa_additional', '2023-04-06', '2024-04-05', '0', NULL),
    ('2023-24', 'income', 'dividend_allowance', '2023-04-06', '2024-04-05', '1000', NULL),
    ('2023-24', 'income', 'dividend_ordinary_rate', '2023-04-06', '2024-04-05', NULL, '0.0875'),
    ('2023-24', 'income', 'dividend_upper_rate', '2023-04-06', '2024-04-05', NULL, '0.3375'),
    ('2023-24', 'income', 'dividend_additional_rate', '2023-04-06', '2024-04-05', NULL, '0.3935'),
    ('2023-24', 'income', 'class4_lower_profits_limit', '2023-04-06', '2024-04-05', '12570', NULL),
    ('2023-24', 'income', 'class4_upper_profits_limit', '2023-04-06', '2024-04-05', '50270', NULL),
    ('2023-24', 'income', 'class4_main_rate', '2023-04-06', '2024-04-05', NULL, '0.09'),
    ('2023-24', 'income', 'class4_additional_rate', '2023-04-06', '2024-04-05', NULL, '0.02'),
    ('2023-24', 'income', 'poa_threshold', '2023-04-06', '2024-04-05', '1000', NULL),
    ('2023-24', 'income', 'poa_deducted_at_source_fraction', '2023-04-06', '2024-04-05', NULL, '0.80'),
    ('2024-25', 'income', 'personal_allowance', '2024-04-06', '2025-04-05', '12570', NULL),
    ('2024-25', 'income', 'pa_taper_threshold', '2024-04-06', '2025-04-05', '100000', NULL),
    ('2024-25', 'income', 'pa_taper_rate', '2024-04-06', '2025-04-05', NULL, '0.5'),
    ('2024-25', 'income', 'basic_rate_limit', '2024-04-06', '2025-04-05', '37700', NULL),
    ('2024-25', 'income', 'higher_rate_limit', '2024-04-06', '2025-04-05', '125140', NULL),
    ('2024-25', 'income', 'basic_rate', '2024-04-06', '2025-04-05', NULL, '0.20'),
    ('2024-25', 'income', 'higher_rate', '2024-04-06', '2025-04-05', NULL, '0.40'),
    ('2024-25', 'income', 'additional_rate', '2024-04-06', '2025-04-05', NULL, '0.45'),
    ('2024-25', 'income', 'savings_starting_rate_limit', '2024-04-06', '2025-04-05', '5000', NULL),
    ('2024-25', 'income', 'savings_starting_rate', '2024-04-06', '2025-04-05', NULL, '0'),
    ('2024-25', 'income', 'savings_basic_rate', '2024-04-06', '2025-04-05', NULL, '0.20'),
    ('2024-25', 'income', 'savings_higher_rate', '2024-04-06', '2025-04-05', NULL, '0.40'),
    ('2024-25', 'income', 'savings_additional_rate', '2024-04-06', '2025-04-05', NULL, '0.45'),
    ('2024-25', 'income', 'psa_basic', '2024-04-06', '2025-04-05', '1000', NULL),
    ('2024-25', 'income', 'psa_higher', '2024-04-06', '2025-04-05', '500', NULL),
    ('2024-25', 'income', 'psa_additional', '2024-04-06', '2025-04-05', '0', NULL),
    ('2024-25', 'income', 'dividend_allowance', '2024-04-06', '2025-04-05', '500', NULL),
    ('2024-25', 'income', 'dividend_ordinary_rate', '2024-04-06', '2025-04-05', NULL, '0.0875'),
    ('2024-25', 'income', 'dividend_upper_rate', '2024-04-06', '2025-04-05', NULL, '0.3375'),
    ('2024-25', 'income', 'dividend_additional_rate', '2024-04-06', '2025-04-05', NULL, '0.3935'),
    ('2024-25', 'income', 'class4_lower_profits_limit', '2024-04-06', '2025-04-05', '12570', NULL),
    ('2024-25', 'income', 'class4_upper_profits_limit', '2024-04-06', '2025-04-05', '50270', NULL),
    ('2024-25', 'income', 'class4_main_rate', '2024-04-06', '2025-04-05', NULL, '0.06'),
    ('2024-25', 'income', 'class4_additional_rate', '2024-04-06', '2025-04-05', NULL, '0.02'),
    ('2024-25', 'income', 'poa_threshold', '2024-04-06', '2025-04-05', '1000', NULL),
    ('2024-25', 'income', 'poa_deducted_at_source_fraction', '2024-04-06', '2025-04-05', NULL, '0.80'),
    ('2025-26', 'income', 'personal_allowance', '2025-04-06', '2026-04-05', '12570', NULL),
    ('2025-26', 'income', 'pa_taper_threshold', '2025-04-06', '2026-04-05', '100000', NULL),
    ('2025-26', 'income', 'pa_taper_rate', '2025-04-06', '2026-04-05', NULL, '0.5'),
    ('2025-26', 'income', 'basic_rate_limit', '2025-04-06', '2026-04-05', '37700', NULL),
    ('2025-26', 'income', 'higher_rate_limit', '2025-04-06', '2026-04-05', '125140', NULL),
    ('2025-26', 'income', 'basic_rate', '2025-04-06', '2026-04-05', NULL, '0.20'),
    ('2025-26', 'income', 'higher_rate', '2025-04-06', '2026-04-05', NULL, '0.40'),
    ('2025-26', 'income', 'additional_rate', '2025-04-06', '2026-04-05', NULL, '0.45'),
    ('2025-26', 'income', 'savings_starting_rate_limit', '2025-04-06', '2026-04-05', '5000', NULL),
    ('2025-26', 'income', 'savings_starting_rate', '2025-04-06', '2026-04-05', NULL, '0'),
    ('2025-26', 'income', 'savings_basic_rate', '2025-04-06', '2026-04-05', NULL, '0.20'),
    ('2025-26', 'income', 'savings_higher_rate', '2025-04-06', '2026-04-05', NULL, '0.40'),
    ('2025-26', 'income', 'savings_additional_rate', '2025-04-06', '2026-04-05', NULL, '0.45'),
    ('2025-26', 'income', 'psa_basic', '2025-04-06', '2026-04-05', '1000', NULL),
    ('2025-26', 'income', 'psa_higher', '2025-04-06', '2026-04-05', '500', NULL),
    ('2025-26', 'income', 'psa_additional', '2025-04-06', '2026-04-05', '0', NULL),
    ('2025-26', 'income', 'dividend_allowance', '2025-04-06', '2026-04-05', '500', NULL),
    ('2025-26', 'income', 'dividend_ordinary_rate', '2025-04-06', '2026-04-05', NULL, '0.0875'),
    ('2025-26', 'income', 'dividend_upper_rate', '2025-04-06', '2026-04-05', NULL, '0.3375'),
    ('2025-26', 'income', 'dividend_additional_rate', '2025-04-06', '2026-04-05', NULL, '0.3935'),
    ('2025-26', 'income', 'class4_lower_profits_limit', '2025-04-06', '2026-04-05', '12570', NULL),
    ('2025-26', 'income', 'class4_upper_profits_limit', '2025-04-06', '2026-04-05', '50270', NULL),
    ('2025-26', 'income', 'class4_main_rate', '2025-04-06', '2026-04-05', NULL, '0.06'),
    ('2025-26', 'income', 'class4_additional_rate', '2025-04-06', '2026-04-05', NULL, '0.02'),
    ('2025-26', 'income', 'poa_threshold', '2025-04-06', '2026-04-05', '1000', NULL),
    ('2025-26', 'income', 'poa_deducted_at_source_fraction', '2025-04-06', '2026-04-05', NULL, '0.80'),
    ('2026-27', 'income', 'personal_allowance', '2026-04-06', '2027-04-05', '12570', NULL),
    ('2026-27', 'income', 'pa_taper_threshold', '2026-04-06', '2027-04-05', '100000', NULL),
    ('2026-27', 'income', 'pa_taper_rate', '2026-04-06', '2027-04-05', NULL, '0.5'),
    ('2026-27', 'income', 'basic_rate_limit', '2026-04-06', '2027-04-05', '37700', NULL),
    ('2026-27', 'income', 'higher_rate_limit', '2026-04-06', '2027-04-05', '125140', NULL),
    ('2026-27', 'income', 'basic_rate', '2026-04-06', '2027-04-05', NULL, '0.20'),
    ('2026-27', 'income', 'higher_rate', '2026-04-06', '2027-04-05', NULL, '0.40'),
    ('2026-27', 'income', 'additional_rate', '2026-04-06', '2027-04-05', NULL, '0.45'),
    ('2026-27', 'income', 'savings_starting_rate_limit', '2026-04-06', '2027-04-05', '5000', NULL),
    ('2026-27', 'income', 'savings_starting_rate', '2026-04-06', '2027-04-05', NULL, '0'),
    ('2026-27', 'income', 'savings_basic_rate', '2026-04-06', '2027-04-05', NULL, '0.20'),
    ('2026-27', 'income', 'savings_higher_rate', '2026-04-06', '2027-04-05', NULL, '0.40'),
    ('2026-27', 'income', 'savings_additional_rate', '2026-04-06', '2027-04-05', NULL, '0.45'),
    ('2026-27', 'income', 'psa_basic', '2026-04-06', '2027-04-05', '1000', NULL),
    ('2026-27', 'income', 'psa_higher', '2026-04-06', '2027-04-05', '500', NULL),
    ('2026-27', 'income', 'psa_additional', '2026-04-06', '2027-04-05', '0', NULL),
    ('2026-27', 'income', 'dividend_allowance', '2026-04-06', '2027-04-05', '500', NULL),
    ('2026-27', 'income', 'dividend_ordinary_rate', '2026-04-06', '2027-04-05', NULL, '0.1075'),
    ('2026-27', 'income', 'dividend_upper_rate', '2026-04-06', '2027-04-05', NULL, '0.3575'),
    ('2026-27', 'income', 'dividend_additional_rate', '2026-04-06', '2027-04-05', NULL, '0.3935'),
    ('2026-27', 'income', 'class4_lower_profits_limit', '2026-04-06', '2027-04-05', '12570', NULL),
    ('2026-27', 'income', 'class4_upper_profits_limit', '2026-04-06', '2027-04-05', '50270', NULL),
    ('2026-27', 'income', 'class4_main_rate', '2026-04-06', '2027-04-05', NULL, '0.06'),
    ('2026-27', 'income', 'class4_additional_rate', '2026-04-06', '2027-04-05', NULL, '0.02'),
    ('2026-27', 'income', 'poa_threshold', '2026-04-06', '2027-04-05', '1000', NULL),
    ('2026-27', 'income', 'poa_deducted_at_source_fraction', '2026-04-06', '2027-04-05', NULL, '0.80');

-- ── pension report (plan 33) ─────────────────────────────────────────────────
-- The user's pension income overrides: the adjusted and threshold income the
-- taper falls back to when the liability computation cannot produce them for a
-- year. NULL means not set, and the year then reports the taper as not
-- assessed rather than assuming no taper. PUT /api/pension/inputs replaces the
-- stored row, so an absent or null field clears the override.
CREATE TABLE IF NOT EXISTS pension_inputs (
    profile_id       TEXT NOT NULL REFERENCES profiles(id),
    tax_year         TEXT NOT NULL,             -- 'YYYY-YY', e.g. '2024-25'
    adjusted_income  TEXT,                      -- Decimal string, user-entered; NULL = not set
    threshold_income TEXT,                      -- Decimal string, user-entered; NULL = not set
    updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (profile_id, tax_year)
);

-- Pension annual allowance parameters (plan 33), England, Wales and Northern
-- Ireland. Sources: GOV.UK "Pension schemes rates"
-- (https://www.gov.uk/government/publications/rates-and-allowances-pension-schemes/pension-schemes-rates),
-- HMRC Pensions Taxation Manual PTM051100 and PTM057100
-- (https://www.gov.uk/hmrc-internal-manuals/pensions-tax-manual/ptm051100),
-- and FA 2004 s228ZA
-- (https://www.legislation.gov.uk/ukpga/2004/12/section/228ZA).
--
-- The annual allowance is 40000 for 2022-23 and 60000 from 2023-24. The taper
-- applies when threshold income exceeds 200000 and adjusted income exceeds
-- 240000 (2022-23) or 260000 (from 2023-24): the allowance drops by 50p per
-- pound above the limit, rounded down to whole pounds and floored at 4000
-- (2022-23) or 10000. Neither income figure includes Gift Aid, per the
-- statutory definitions in s228ZA(4)-(5). The lump sum allowance is 268275
-- from 2024-25; for 2022-23 and 2023-24 the same figure is a quarter of the
-- lifetime allowance (1073100) then in force. 2022-23 is seeded for
-- completeness: it is a carry-forward source when 2025-26 is a displayed year.
INSERT OR IGNORE INTO tax_config (tax_year, kind, rate_kind, valid_from, valid_to, amount, rate) VALUES
    ('2022-23', 'pension', 'pension_annual_allowance', '2022-04-06', '2023-04-05', '40000', NULL),
    ('2022-23', 'pension', 'pension_taper_threshold_income', '2022-04-06', '2023-04-05', '200000', NULL),
    ('2022-23', 'pension', 'pension_taper_threshold_adjusted', '2022-04-06', '2023-04-05', '240000', NULL),
    ('2022-23', 'pension', 'pension_taper_rate', '2022-04-06', '2023-04-05', NULL, '0.5'),
    ('2022-23', 'pension', 'pension_taper_minimum_allowance', '2022-04-06', '2023-04-05', '4000', NULL),
    ('2022-23', 'pension', 'pension_lump_sum_allowance', '2022-04-06', '2023-04-05', '268275', NULL),
    ('2023-24', 'pension', 'pension_annual_allowance', '2023-04-06', '2024-04-05', '60000', NULL),
    ('2023-24', 'pension', 'pension_taper_threshold_income', '2023-04-06', '2024-04-05', '200000', NULL),
    ('2023-24', 'pension', 'pension_taper_threshold_adjusted', '2023-04-06', '2024-04-05', '260000', NULL),
    ('2023-24', 'pension', 'pension_taper_rate', '2023-04-06', '2024-04-05', NULL, '0.5'),
    ('2023-24', 'pension', 'pension_taper_minimum_allowance', '2023-04-06', '2024-04-05', '10000', NULL),
    ('2023-24', 'pension', 'pension_lump_sum_allowance', '2023-04-06', '2024-04-05', '268275', NULL),
    ('2024-25', 'pension', 'pension_annual_allowance', '2024-04-06', '2025-04-05', '60000', NULL),
    ('2024-25', 'pension', 'pension_taper_threshold_income', '2024-04-06', '2025-04-05', '200000', NULL),
    ('2024-25', 'pension', 'pension_taper_threshold_adjusted', '2024-04-06', '2025-04-05', '260000', NULL),
    ('2024-25', 'pension', 'pension_taper_rate', '2024-04-06', '2025-04-05', NULL, '0.5'),
    ('2024-25', 'pension', 'pension_taper_minimum_allowance', '2024-04-06', '2025-04-05', '10000', NULL),
    ('2024-25', 'pension', 'pension_lump_sum_allowance', '2024-04-06', '2025-04-05', '268275', NULL),
    ('2025-26', 'pension', 'pension_annual_allowance', '2025-04-06', '2026-04-05', '60000', NULL),
    ('2025-26', 'pension', 'pension_taper_threshold_income', '2025-04-06', '2026-04-05', '200000', NULL),
    ('2025-26', 'pension', 'pension_taper_threshold_adjusted', '2025-04-06', '2026-04-05', '260000', NULL),
    ('2025-26', 'pension', 'pension_taper_rate', '2025-04-06', '2026-04-05', NULL, '0.5'),
    ('2025-26', 'pension', 'pension_taper_minimum_allowance', '2025-04-06', '2026-04-05', '10000', NULL),
    ('2025-26', 'pension', 'pension_lump_sum_allowance', '2025-04-06', '2026-04-05', '268275', NULL),
    ('2026-27', 'pension', 'pension_annual_allowance', '2026-04-06', '2027-04-05', '60000', NULL),
    ('2026-27', 'pension', 'pension_taper_threshold_income', '2026-04-06', '2027-04-05', '200000', NULL),
    ('2026-27', 'pension', 'pension_taper_threshold_adjusted', '2026-04-06', '2027-04-05', '260000', NULL),
    ('2026-27', 'pension', 'pension_taper_rate', '2026-04-06', '2027-04-05', NULL, '0.5'),
    ('2026-27', 'pension', 'pension_taper_minimum_allowance', '2026-04-06', '2027-04-05', '10000', NULL),
    ('2026-27', 'pension', 'pension_lump_sum_allowance', '2026-04-06', '2027-04-05', '268275', NULL);

-- ── income model (plan 30) ───────────────────────────────────────────────────
-- Per-profile income: sources (an employer or a business), one record per
-- period with its line items, and annual figures (P60, annual accounts) kept
-- as checks that are compared with the summed records and never added to them.
-- Money is TEXT Decimal; id arrays are JSON TEXT. This file runs on every open,
-- so existing databases pick the tables up too.
CREATE TABLE IF NOT EXISTS income_sources (
    id                   TEXT PRIMARY KEY,
    profile_id           TEXT NOT NULL REFERENCES profiles(id),
    source_type          TEXT NOT NULL,                -- employment | self_employment | property | other
    name                 TEXT NOT NULL,
    identifiers          TEXT NOT NULL DEFAULT '{}',   -- JSON: paye_reference, payroll_id, description, accounting_basis
    account_ids          TEXT NOT NULL DEFAULT '[]',   -- self_employment: business bank accounts
    expense_category_map TEXT NOT NULL DEFAULT '{}',   -- self_employment: {category_id: line_type}
    sync_kind            TEXT,                         -- unused (legacy column, never read)
    active               INTEGER NOT NULL DEFAULT 1,
    notes                TEXT,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_income_sources_profile ON income_sources(profile_id);

CREATE TABLE IF NOT EXISTS income_records (
    id              TEXT PRIMARY KEY,
    source_id       TEXT NOT NULL REFERENCES income_sources(id),
    kind            TEXT NOT NULL DEFAULT 'period',   -- period | year_end_adjustment
    period_start    TEXT NOT NULL,
    period_end      TEXT NOT NULL,
    pay_date        TEXT,                             -- employment: PAYE is by payment date
    tax_year        TEXT NOT NULL,                    -- derived server-side
    currency        TEXT NOT NULL DEFAULT 'GBP',
    transaction_ids TEXT NOT NULL DEFAULT '[]',       -- optional links to bank credits
    document_ids    TEXT NOT NULL DEFAULT '[]',
    origin          TEXT NOT NULL DEFAULT 'manual',   -- manual | parse | adjustment
    external_ref    TEXT,                             -- optional external reference
    notes           TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_income_records_source_year ON income_records(source_id, tax_year);
CREATE UNIQUE INDEX IF NOT EXISTS idx_income_records_ext ON income_records(source_id, origin, external_ref)
    WHERE external_ref IS NOT NULL;

CREATE TABLE IF NOT EXISTS income_line_items (
    id                  TEXT PRIMARY KEY,
    record_id           TEXT NOT NULL REFERENCES income_records(id) ON DELETE CASCADE,
    line_type           TEXT NOT NULL,                -- see backend/src/income/line_types.rs
    amount              TEXT NOT NULL,                -- non-negative except on year_end_adjustment records
    currency            TEXT NOT NULL,
    basis               TEXT NOT NULL DEFAULT 'period',  -- period | year_to_date (YTD is never summed)
    label               TEXT,
    investment_event_id TEXT REFERENCES investments(id) ON DELETE SET NULL  -- rsu_vest_value only
);
CREATE INDEX IF NOT EXISTS idx_income_line_items_record ON income_line_items(record_id);

-- rsu_vest_value lines link to many vest events. The old single
-- income_line_items.investment_event_id column is read for old data and never written.
CREATE TABLE IF NOT EXISTS income_line_item_vests (
    line_item_id        TEXT NOT NULL REFERENCES income_line_items(id) ON DELETE CASCADE,
    investment_event_id TEXT NOT NULL REFERENCES investments(id) ON DELETE CASCADE,
    PRIMARY KEY (line_item_id, investment_event_id)
);
CREATE INDEX IF NOT EXISTS idx_income_line_item_vests_event ON income_line_item_vests(investment_event_id);

CREATE TABLE IF NOT EXISTS income_checks (
    id           TEXT PRIMARY KEY,
    source_id    TEXT NOT NULL REFERENCES income_sources(id),
    tax_year     TEXT NOT NULL,
    check_type   TEXT NOT NULL,                       -- p60 | annual_accounts
    figures      TEXT NOT NULL,                       -- JSON [{line_type, amount, currency}]
    document_ids TEXT NOT NULL DEFAULT '[]',
    notes        TEXT,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL,
    UNIQUE(source_id, tax_year, check_type)
);
