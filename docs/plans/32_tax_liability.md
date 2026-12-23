# 32 - UK tax liability: the final bill for one profile and one tax year

Status: plan only, no code touched. Branch: `feat/tax-year-pdf` (worktree
`fynance-tax-pdf`). Written 2026-12-23.

Public repo: synthetic figures only. Every amount in this plan, the tests, the mock data, commits
and PR text is invented. No real names, employers or figures.

## Read this first: two things the request assumed that are not true today

1. **Dividend income cannot be identified in the data model.** There is no dividend category type
   and no dividend investment event. The default "Investments" category
   (`backend/config/categories.yaml:15`) is typed `interest_taxable` and described as "Taxable
   dividends, distributions and interest", so dividends today are counted as savings interest in
   the tax summary. Decision D3 below adds two category types to fix this. Until a user retags or
   creates a dividend category, dividends stay inside interest and get taxed at savings rates; the
   page says so.
2. **"Tax deducted at source" has no home in the data.** Payslips carry PAYE (`paye_tax`), but
   nothing records tax withheld on interest or other income. Decision D5 adds a user-entered figure
   to `tax_inputs`.

Also noted: I could not check which tax years the owner's data actually covers (no database access
by rule). The plan seeds 2023-24 to 2026-27, matching the years `tax_config` already seeds for CGT
and the owner's statement "2023-24 to current". Today is 2026-12-23, so the current year is 2026-27.

## Goal

For one taxpayer profile and one UK tax year, compute the whole self-assessment bill: income tax
(personal allowance with taper, basic/higher/additional bands, savings starting rate and personal
savings allowance, dividend allowance and rates, Gift Aid band extension), Class 4 National
Insurance on self-employment profit (see D8), and CGT from the existing engine; subtract tax already
paid; show the balance due or the refund, with payments on account flagged. Every step is visible on
the Tax page, and the same computation is page 1 of the downloadable PDF tax pack. Rates and
allowances come from seeded, overridable config, never from literals in the computation.

## What I read

`CLAUDE.md`; plans 28, 29 (headings and contract sections), 30, and 31 (from branch
`docs/url-view-state-rule`; it is not on this branch); `backend/src/tax.rs`;
`backend/src/server/routes/tax.rs`; `backend/src/server/routes/capital_gains.rs`;
`backend/src/income/summary.rs`; `db/sql/schema.sql` (tax_config, tax_inputs, seed, income
tables); `backend/src/storage/db.rs` (tax config/inputs storage at 5673-5794, `migrate_schema`
6771-6983, the seeding tests at 10694-10870); `backend/src/model.rs` (CategoryType, TaxInputs,
PutTaxConfigPayload); `backend/src/server/mod.rs` route block; `frontend/src/pages/Tax.tsx`;
`frontend/src/pages/tax/*` including the PDF coder's commit `8147305` (`pdf/tax_pack_data.ts`,
`pdf/tax_pack_document.tsx`, `pdf/tax_pack_button.tsx`, `pdf/pdf_format.ts`);
`frontend/src/lib/category_types.ts`; the tax methods in `api/service.ts`, `real_service.ts`,
`mock_service.ts`; `hooks/data/use_tax.ts`; `.github/workflows/ci.yml`; branch
`rsu-multi-vest-link` diff stat (touches `model.rs`, `income/summary.rs`,
`routes/income_import.rs`). I did not open `cgt_pdf_document.tsx` beyond its diff in the PDF commit,
`docs/api.html` beyond the tax-config entries, or `routes/docs.rs` beyond the tax-summary path.

## Decisions taken (reversible unless marked)

- **D1. Config lives in `tax_config` as a new `kind = 'income'`.** One row per parameter per tax
  year; the existing `rate_kind` column carries the parameter key (for example
  `personal_allowance`), `valid_from`/`valid_to` span the whole tax year, and either `amount` or
  `rate` is set according to the key. No schema change to `tax_config` (the primary key
  `(tax_year, kind, rate_kind, valid_from)` already fits). The CGT code is unaffected because
  `rate_bands_for` filters `kind == "rate"` and `aea_for` filters `kind == "aea"`. Rows are seeded
  by extending the `INSERT OR IGNORE` block in `schema.sql`, which runs on every open, so existing
  databases pick them up and user edits survive, exactly like the CGT rows.
- **D2. `PUT /api/tax-config` replaces by family, not by year.** Today it deletes the whole year and
  inserts the payload. With income rows in the same table, an API caller that PUTs only CGT rows
  would silently delete the year's income parameters. New rule: the write deletes the existing rows
  of each family present in the payload (family `cgt` = kinds `aea` and `rate`; family `income` =
  kind `income`) and inserts the payload. An empty `entries` list still clears the year. The
  existing test `putting_config_replaces_the_year_rather_than_merging` still holds (its payload is
  CGT-family, so the AEA row is still removed); its `len() == 5` precondition must filter to CGT
  kinds. No frontend calls this PUT today (checked).
- **D3. Two new category types: `dividend_taxable` and `dividend_non_taxable`.** Mirrors the existing
  income/interest/donation pairs, so the frontend's group model (`category_types.ts`) gains one
  "Dividend" group and the Settings type picker shows it automatically. `categories.yaml` gains a
  "Dividends" leaf under Income (`dividend_taxable`) and the "Investments" description drops the
  word "dividends". Fresh databases get the leaf; existing databases do not (default categories
  are seeded only into an empty table, `db.rs:6626`), so the owner creates or retags one category.
  ISA dividends go in `dividend_non_taxable` (shown as excluded). The column is TEXT with no CHECK,
  so no migration. Marked *sticky*: once data uses the new types, removing them needs a data fix.
- **D4. The backend owns all tax arithmetic.** The endpoint returns structured figures plus an
  ordered `steps` list of plain-English working lines. The page and the PDF render `steps` and the
  `items` list; neither does tax maths in TypeScript. This keeps page and PDF identical by
  construction.
- **D5. `tax_inputs` gains two user-entered columns:** `tax_deducted_at_source` (tax withheld on
  interest or other income, default 0) and `payments_on_account_paid` (payments on account already
  made towards this year, default 0). Both reduce the balance. Probe-based migration block 20.
  A third, `earlier_years_underpaid_in_code` (default 0), is the part of this year's PAYE collected
  for earlier years through the tax code; it is shown as its own negative `tax_paid` line and
  taken off the PAYE credited, so it raises the balance rather than reducing it.
- **D6. PAYE comes from the summed payslip records, never directly from the P60.** The figure is
  `Σ employment[].boxes.tax` from the existing summary (period records plus any year-end
  adjustment), which honours plan 30's "checks are compared, never summed". When a P60 check has
  status `gap`, a warning names the difference and points at "Create year-end adjustment". Same for
  pay (`boxes.pay`, which is taxable pay, else gross).
- **D7. Student loan is information only.** Employer deductions (`boxes.student_loan`,
  `boxes.postgraduate_loan`) are shown with a note; they are not part of the liability or the
  balance. The plan type is not stored, so any further self-assessment repayment cannot be computed
  without new data. Not trivial, so excluded.
- **D8. Class 4 NIC is included; Class 2 is not.** Class 4 is part of the self-assessment bill for a
  self-employed profile, and leaving it out would make "balance due" wrong for the partner profile.
  It is two config-driven bands. Class 2 (compulsory only up to 2023-24) is a warning line when
  there is self-employment profit. See Q1.
- **D9. Self-employment profit uses the better of actual expenses and the trading allowance.**
  `profit = max(0, turnover - max(total_expenses, TRADING_ALLOWANCE))`, with the item saying which
  was used. A negative profit counts as 0 with a warning ("trading loss not relieved here").
  `TRADING_ALLOWANCE` stays the existing constant in `income/line_types.rs` (out of scope to move).
- **D10. CGT reuses the engine with a derived band headroom.** The liability computes the unused
  (Gift Aid extended) basic-rate band and passes it to `tax::compute_tax` as
  `allowable_income_remaining`, without writing it to `tax_inputs`. The stored value and the
  derived value are both returned, so the page can say "the CGT report uses X; this computation
  derived Y". The CGT report itself is unchanged. If the CGT engine refuses (missing FX rate,
  joint account guard, uncovered disposal), the liability still returns with `cgt.status =
  unavailable`, the reason, CGT excluded from the totals, and a warning.
- **D11. Rounding.** Income amounts are used to the penny. Each tax slice is
  `(amount * rate).round_dp(2)`, the same rounding the CGT engine uses. The taper reduction is
  `floor((ANI - threshold) * taper_rate)` to whole pounds, capped at the allowance, which matches
  "£1 for every £2". Gift Aid gross is `(net / (1 - basic_rate)).round_dp(2)`. HMRC's own
  calculation rounds return entries to whole pounds, so a result can differ from an SA302 by
  pennies to a few pounds; the page footnote says so.
- **D12. Payments on account: information only.** Relevant amount = income tax + Class 4 minus PAYE
  minus tax deducted at source (CGT and student loan excluded). Flagged as required when the
  relevant amount exceeds `poa_threshold` and PAYE plus tax at source is less than
  `poa_deducted_at_source_fraction` of income tax + Class 4. Shows each instalment (half the
  relevant amount) and the two due dates (31 January and 31 July after the year ends). Not added to
  the balance.
- **D13. New code lives in a new module `backend/src/liability/`**, not in `tax.rs`, `model.rs` or
  `income/summary.rs`. The RSU branch is editing `model.rs` and `summary.rs`; keeping new types and
  logic out of those files keeps merges clean. The only `model.rs` edits are the two `CategoryType`
  variants and the `TaxInputs` / `PutTaxInputsPayload` fields, which are far from the RSU hunks.
- **D14. Scope limits, stated on the page:** England/Wales/NI rates only (assumes not a Scottish
  taxpayer); no property income (property/other sources are listed as excluded with a warning);
  no relief-at-source pension contributions, marriage allowance, blind person's allowance, High
  Income Child Benefit Charge, foreign tax credit relief or Gift Aid carry-back.
- **D15. Endpoint.** `GET /api/tax/liability/:tax_year?profile_id=` returning `TaxLiability`. The
  Tax page and the PDF call the same endpoint through the same service method.
- **D16. One-page Summary PDF.** The Tax page download offers "Full calculation" (the pack) and
  "Summary": one A4 page laid out like HMRC's tax calculation summary (income by type, tax by
  band, tax deducted, Class 4, capital gains, payments on account, the balance). It is built from
  the same `TaxLiability` with no backend change; the only sums are presentational, in whole cents,
  and the last line is `balance` as returned. Foreign interest prints "-" because it is not
  recorded separately.

## Open questions (recommended answer in bold; "yes" accepts all)

- **Q1.** Include Class 4 NIC in the liability (D8)? **Yes.** If no, crew 1 drops the Class 4 step
  and its config keys and the balance is labelled "income tax and CGT only".
- **Q2.** Add `dividend_taxable` / `dividend_non_taxable` category types (D3)? **Yes.** The
  alternative is a user-entered dividend figure in `tax_inputs`, which keeps dividends out of the
  ledger and makes the "list every item" view weaker.
- **Q3.** When payslips and the P60 disagree, use payslips plus a warning (D6)? **Yes.** The
  alternative (prefer the P60 silently) contradicts plan 30.
- **Q4.** Should the liability's derived CGT headroom also be offered as a one-click "use this in the
  CGT report" action (writing `allowable_income_remaining`)? **Not in this build**; the page shows
  both values. Easy follow-up.
- **Q5.** Seed only 2023-24 to 2026-27? **Yes.** 2027-28 starts 6 April 2027 and its savings rates
  change (see the figures table); add those rows when the year starts.

## Statutory figures to seed (England, Wales, NI)

Key catalogue (one Rust table, `liability/params.rs`, with label and amount-or-rate per key):

| key | kind | 2023-24 | 2024-25 | 2025-26 | 2026-27 |
|---|---|---|---|---|---|
| `personal_allowance` | amount | 12570 | 12570 | 12570 | 12570 |
| `pa_taper_threshold` | amount | 100000 | 100000 | 100000 | 100000 |
| `pa_taper_rate` | rate | 0.5 | 0.5 | 0.5 | 0.5 |
| `basic_rate_limit` | amount | 37700 | 37700 | 37700 | 37700 |
| `higher_rate_limit` | amount | 125140 | 125140 | 125140 | 125140 |
| `basic_rate` | rate | 0.20 | 0.20 | 0.20 | 0.20 |
| `higher_rate` | rate | 0.40 | 0.40 | 0.40 | 0.40 |
| `additional_rate` | rate | 0.45 | 0.45 | 0.45 | 0.45 |
| `savings_starting_rate_limit` | amount | 5000 | 5000 | 5000 | 5000 |
| `savings_starting_rate` | rate | 0 | 0 | 0 | 0 |
| `savings_basic_rate` | rate | 0.20 | 0.20 | 0.20 | 0.20 |
| `savings_higher_rate` | rate | 0.40 | 0.40 | 0.40 | 0.40 |
| `savings_additional_rate` | rate | 0.45 | 0.45 | 0.45 | 0.45 |
| `psa_basic` | amount | 1000 | 1000 | 1000 | 1000 |
| `psa_higher` | amount | 500 | 500 | 500 | 500 |
| `psa_additional` | amount | 0 | 0 | 0 | 0 |
| `dividend_allowance` | amount | 1000 | 500 | 500 | 500 |
| `dividend_ordinary_rate` | rate | 0.0875 | 0.0875 | 0.0875 | 0.1075 |
| `dividend_upper_rate` | rate | 0.3375 | 0.3375 | 0.3375 | 0.3575 |
| `dividend_additional_rate` | rate | 0.3935 | 0.3935 | 0.3935 | 0.3935 |
| `class4_lower_profits_limit` | amount | 12570 | 12570 | 12570 | 12570 |
| `class4_upper_profits_limit` | amount | 50270 | 50270 | 50270 | 50270 |
| `class4_main_rate` | rate | 0.09 | 0.06 | 0.06 | 0.06 |
| `class4_additional_rate` | rate | 0.02 | 0.02 | 0.02 | 0.02 |
| `poa_threshold` | amount | 1000 | 1000 | 1000 | 1000 |
| `poa_deducted_at_source_fraction` | rate | 0.80 | 0.80 | 0.80 | 0.80 |

Savings rates are separate keys from the main rates on purpose: from 2027-28 they diverge (see
below), so that year needs rows, not code. `basic_rate_limit` and `higher_rate_limit` are limits on
taxable income (after allowances), as in the legislation.

How sure I am:

- **Checked on GOV.UK this session:** personal allowance, £100,000 income limit, basic rate limit,
  £125,140 additional threshold, 20/40/45 and the £5,000 starting rate for all four years ("Income
  Tax rates and allowances: current and past"); dividend allowance £1,000 then £500 (same page);
  2026-27 dividend rates 10.75/35.75/39.35, PSA £1,000/£500 and starting rate £5,000 (Budget
  "Annex A: rates and allowances"); Class 4 limits and rates for all four years (9% in 2023-24,
  then 6%; 2% above the upper limit) ("Rates and allowances: National Insurance contributions").
- **Confident but not re-checked this session (crew 1 must verify against GOV.UK and record the
  source URL in a comment):** dividend rates 8.75/33.75/39.35 for 2023-24 to 2025-26; PSA
  £1,000/£500/£0 for 2023-24 to 2025-26; payments-on-account £1,000 threshold and 80% test; Gift
  Aid grossing at the basic rate (net / 0.8).
- **Could not verify, not seeded:** 2027-28 savings rates. Sources disagree (22/42/47 is the better
  supported reading); confirm on GOV.UK before adding that year.
- **My own interpretation, verify:** the taper rounding in D11, and taking the PSA band from total
  taxable income including dividends (strictly ">" the extended limit).
- Welsh rates currently equal England's; the plan relies on that. Scottish rates are not modelled.

## The computation (crew 1 implements exactly this)

Inputs are in the preferred currency (the summary already converts).

1. **Gather** (`liability/gather.rs`, takes `&Db`, no second lock):
   - `summary = income::summary::compute_tax_year_summary(db, profile, year, fx)`.
   - Non-savings: each employment source's `boxes.pay` (item per employer); each self-employment
     source's profit per D9 (item per business).
   - Savings: `summary.interest.taxable_total` (items per account from `by_account`). Excluded:
     `non_taxable` per account.
   - Dividends: `db.account_legs_for_profile(profile, start, end, &["dividend_taxable",
     "dividend_non_taxable"])`, inflows only, converted with `fx.convert` and split equally across
     the account's profiles (same rule as interest, D4 of plan 30). Taxable vs excluded items.
   - Gift Aid: `summary.donations.gift_aid_total` (net). Excluded: `non_gift_aid_total`.
   - Other excluded or info items: `income_non_taxable` inflows (same leg query), employee NI,
     employee pension, gross pay minus taxable pay where positive, RSU vest value (info: "already
     inside taxable pay"), student loans (info, D7), net pay (info), property/other sources (excluded,
     warning).
   - Tax paid: per employer `boxes.tax`; `tax_inputs.tax_deducted_at_source`;
     `tax_inputs.payments_on_account_paid`.
   - Params: `db.get_tax_config(year)` filtered to `kind = 'income'`, resolved into an
     `IncomeTaxParams` struct. Any missing key: 400 `tax_config_incomplete` naming the keys.
   - CGT disposals: extract from `routes/capital_gains.rs::get_capital_gains` a helper that loads the
     ledger for one profile (`profile_ids = [profile]`), runs the engine for the tax-year window,
     and returns `Vec<DisposalForTax>`; the existing handler calls the same helper so behaviour is
     unchanged. CGT entries are the year's `aea`/`rate` rows; inputs are the stored `tax_inputs`
     with `allowable_income_remaining` replaced by step 9's headroom.
2. **Gift Aid gross** `G = round2(net / (1 - basic_rate))`.
3. **Total income** `T = NS + S + D`. **Adjusted net income** `ANI = max(0, T - G)`.
4. **Personal allowance** `PA = personal_allowance - min(personal_allowance,
   floor(max(0, ANI - pa_taper_threshold) * pa_taper_rate))`.
5. **Set PA against** non-savings, then savings, then dividends. Taxable parts `NSt`, `St`, `Dt`.
6. **Extended limits** `BRL = basic_rate_limit + G`, `HRL = higher_rate_limit + G`.
7. **Slice non-savings** from band position 0: basic up to BRL, higher up to HRL, additional above.
8. **Slice savings** from the current position: first the starting-rate band
   `max(0, savings_starting_rate_limit - NSt)` at `savings_starting_rate`; then the PSA, chosen by
   total taxable income `NSt + St + Dt`: above HRL `psa_additional`, else above BRL `psa_higher`,
   else `psa_basic`, at 0%; then the rest at the savings basic/higher/additional rates by band.
   Nil-rate slices use band space.
9. **Slice dividends**: `dividend_allowance` at 0% (uses band space), then the rest at the
   dividend rates by band. **CGT headroom** `= max(0, BRL - (NSt + St + Dt))`.
10. Every slice is emitted, nil-rate ones included: `{income_type, band, amount, rate, tax}`.
    `income_tax = Σ tax`.
11. **Class 4** on total self-employment profit: main rate between the lower and upper profits
    limits, additional rate above.
12. **CGT** via `tax::compute_tax` (D10).
13. `total_liability = income_tax + class4 + cgt_tax`. `total_paid = PAYE - earlier_years_underpaid_in_code + at source + POA paid`.
    `balance = total_liability - total_paid` (positive due by 31 January after the year ends,
    negative refund, zero nil).
14. **Payments on account** per D12.
15. **Warnings**: summary warnings passed through; P60 gaps (D6); dividend category missing note when
    there is taxable interest from a category named like investments (keep it simple: one static
    note when no dividend legs exist and taxable interest is non-zero); trading loss; property or
    other sources ignored; Class 2 not included when there is self-employment profit; Gift Aid
    charge when `income_tax + cgt_tax < G - net`; earlier years amount larger than the PAYE recorded
    (scope caveats live in the footnote, D14).

## Response contract (`TaxLiability`, ts-rs exported, money as decimal strings)

Crew 1 pushes this as a contract commit (types plus regenerated bindings) before the logic, so crews
2 and 3 can code against it. Field names are binding; crew 1 may add fields, not rename.

```
TaxLiability {
  tax_year, profile_id, start_date, end_date, currency,
  items: [LiabilityItem { key, label, source: employment|self_employment|interest|dividends|
          donations|other, source_id?: string, amount,
          treatment: non_savings|savings|dividends|relief|excluded|info, note?: string }],
  totals: { non_savings, savings, dividends, total_income },
  gift_aid: { net_paid, gross, band_extension },
  adjusted_net_income,
  personal_allowance: { standard, reduction, available, against_non_savings, against_savings,
                        against_dividends },
  taxable: { non_savings, savings, dividends, total },
  limits: { basic_rate_limit, higher_rate_limit },          // extended by Gift Aid
  slices: [TaxSlice { income_type: non_savings|savings|dividends,
           band: starting|personal_savings|dividend_allowance|basic|higher|additional,
           amount, rate, tax }],
  income_tax,
  class4: { profits, main_amount, main_rate, additional_amount, additional_rate, total } | null,
  cgt: { status: computed|unavailable|none, derived_headroom, stored_headroom,
         computation?: TaxComputation, reason?: string, tax },
  total_liability,
  tax_paid: [{ key, label, amount }], total_paid,
  balance, outcome: due|refund|nil, balance_due_by?: string,
  payments_on_account: { required, relevant_amount, each, due_dates: [string], reason },
  student_loan: { deducted_by_employer, postgraduate_deducted_by_employer, note },
  parameters: [{ key, label, amount?: string, rate?: string }],
  steps: [ComputationStep { key, label, amount?: string, detail?: string,
          kind: income|subtotal|deduction|tax|total|info }],
  warnings: [string]
}
```

Errors: 400 `invalid_tax_year`, 400 `missing_profile_id`, 400 `profile_not_found` (reuse
`require_profile`), 400 `tax_config_incomplete`.

## Parts (three crews, disjoint files)

### Crew 1: backend config, computation, endpoint, tests (starts first)

Owns:
- `backend/src/liability/` (new): `mod.rs`, `params.rs` (key catalogue, resolve from
  `TaxConfigEntry`), `compute.rs` (pure, no DB, mirrors `tax.rs` style), `gather.rs` (DB and
  summary gathering, CGT call), `types.rs` (response types with `#[derive(TS)]` exporting to
  `frontend/src/bindings/`).
- `backend/src/lib.rs` (one `pub mod liability;`).
- `backend/src/model.rs`: only `CategoryType` (two variants in the enum, `as_str`, `label`, `parse`,
  `ALL`) and `TaxInputs` / `PutTaxInputsPayload` (two fields each). New payload fields get
  `#[serde(default)]` and `#[ts(optional)]` so existing frontend callers of `putTaxInputs` still
  type-check. Do not touch income or RSU types.
- `backend/config/categories.yaml` (Dividends leaf, Investments description).
- `db/sql/schema.sql`: income-parameter seed rows; the two `tax_inputs` columns in `CREATE TABLE`;
  update the `tax_config` header comment for the new kind.
- `backend/src/storage/db.rs`: `put_tax_config` family replace (D2); `get_tax_inputs` /
  `put_tax_inputs` / `row_to_tax_inputs` for the new columns; migration block `20` in
  `migrate_schema` (probe each column with `SELECT <col> FROM tax_inputs LIMIT 0`, then
  `ALTER TABLE tax_inputs ADD COLUMN <col> TEXT NOT NULL DEFAULT '0'`); fix the seeding tests
  (`len() == 5` now filters CGT kinds) and add seed assertions for one income key per year plus the
  2023-24 dividend allowance and 2026-27 dividend rates.
- `backend/src/server/routes/tax.rs`: accept `kind = 'income'` in PUT validation (known key, amount
  vs rate matches the key, amount >= 0, rate in 0..=1); new handler `get_tax_liability`; new
  `tax_inputs` fields in `put_tax_inputs` with `require_non_negative`.
- `backend/src/server/routes/capital_gains.rs`: extract the per-profile disposal helper (no
  behaviour change; existing tests must pass unchanged).
- `backend/src/tax.rs`: only the `TaxInputs` literal in the test helper. Optionally update the doc
  comment on `compute_tax` that says the app "cannot see PAYE income"; it now can, via the liability.
- `backend/src/server/mod.rs`: route `/tax/liability/:tax_year`.
- `backend/src/server/routes/docs.rs` and `docs/api.html`: new endpoint (path param `tax_year`,
  query param `profile_id`, schema), updated `tax-config` text (new kind, family replace), updated
  `tax-inputs` fields.
- `CLAUDE.md` REST API list: one line for the new route. `docs/plans/README.md`: a row for plan 32.
- `backend/tests/tax_liability.rs` (new) and `frontend/src/bindings/*` (regenerated by `cargo test`,
  never hand-edited; includes `category_type_groups.ts`).

Steps: contract commit (types, bindings, route stub returning 501 is acceptable for one commit
only), then params and seed, then compute with unit tests, then gather and handler, then docs.

Unit tests in `liability/compute.rs` (hand-built 2025-26 params unless stated; all figures made up,
all chosen to round exactly):

| case | inputs | expected |
|---|---|---|
| A. starting rate covers savings | pay 14,000; interest 3,000 | NS taxable 1,430, tax 286.00; starting band 3,570 covers all 3,000 at 0%; income tax 286.00 |
| B. starting rate, PSA, then basic | pay 16,000; interest 4,000 | NS 3,430 tax 686.00; starting 1,570 at 0%; PSA 1,000 at 0%; 1,430 at 20% = 286.00; total 972.00 |
| C. PA spills into savings | pay 10,000; interest 8,000 | PA leaves 2,570 against savings; savings taxable 5,430: 5,000 starting, 430 PSA; total 0.00 |
| D. higher rate, PSA 500, dividends | pay 60,000; interest 800; dividends 3,000 | NS 47,430: 7,540.00 + 3,892.00; savings 500 PSA + 300 at 40% = 120.00; dividends 500 allowance + 2,500 at 33.75% = 843.75; total 12,395.75 |
| E. dividend allowance uses band space | pay 42,570; dividends 12,000 | NS 30,000 tax 6,000.00; 500 allowance; 7,200 at 8.75% = 630.00; 4,300 at 33.75% = 1,451.25; total 8,081.25 |
| F. above the taper | pay 110,000 | ANI 110,000, reduction 5,000, PA 7,570; taxable 102,430: 7,540.00 + 25,892.00 = 33,432.00. With PAYE 32,000: balance due 1,432.00; POA not required (95.7% at source > 80%) |
| G. taper plus Gift Aid | pay 110,000; Gift Aid net 4,000 | gross 5,000; ANI 105,000; PA 10,070; taxable 99,930; BRL 42,700: 8,540.00 + 57,230 at 40% = 22,892.00; total 31,432.00 (2,000.00 less than F) |
| H. Gift Aid feeds CGT headroom | pay 45,000; Gift Aid net 800; one gain 10,000 on 2025-09-01, AEA claimed | gross 1,000; taxable 32,430 tax 6,486.00; headroom 6,270 (5,270 without Gift Aid); CGT 6,270 at 18% = 1,128.60 + 730 at 24% = 175.20 = 1,303.80; total 7,789.80 |
| I. additional rate, PSA 0, higher limit extended | pay 150,000; interest 2,000; Gift Aid net 8,000 | gross 10,000; ANI 142,000, PA 0; BRL 47,700, HRL 135,140; 9,540.00 + 87,440 at 40% = 34,976.00 + 14,860 at 45% = 6,687.00; savings 2,000 at 45% = 900.00; total 52,103.00 |
| J. self-employed, Class 4, POA | profit 30,000; nothing paid | income tax 17,430 at 20% = 3,486.00; Class 4 17,430 at 6% = 1,045.80; total 4,531.80; balance due 4,531.80; POA required, each 2,265.90 |
| K. 2023-24 params | dividends 1,500 plus pay 20,000 with 2023-24 params | allowance 1,000 at 0%, 500 at 8.75% = 43.75; NS 7,430 tax 1,486.00; total 1,529.75 |
| L. taper rounding | ANI 100,003 | reduction 1, PA 12,569 |
| M. refund | case A with PAYE 300.00 | balance -14.00, outcome refund |
| N. missing key | params without `dividend_allowance` | error naming the key |

Case H runs the pure income computation and then `tax::compute_tax` with the derived headroom and a
hand-built 2025-26 CGT config, as `tax.rs` tests do. Integration test `tests/tax_liability.rs`
(pattern of `tests/income_core.rs`): 400 without `profile_id`, 400 on a bad year, and a 200 for a
synthetic profile with one employment source and one payslip record created through the API,
asserting `income_tax`, `total_paid`, `balance`, that `items` contains the taxable pay item, and that
seeded parameters are present for 2025-26.

Done when: all the above tests pass; `cargo fmt --check`, `cargo clippy --all-targets -- -D
warnings` and full `cargo test` are green; `python scripts/check_api_docs.py` passes; bindings for
`TaxLiability` and its parts, the updated `TaxInputs`, `PutTaxInputsPayload`, `CategoryType` and
`category_type_groups.ts` are committed; existing CGT tests pass untouched.

Out of scope: any frontend file except generated bindings; `income/summary.rs`; RSU types; the
CGT report's behaviour; Scottish rates; property income.

### Crew 2: Tax page computation card, service methods, mock (after crew 1's contract commit)

Owns:
- `frontend/src/api/service.ts`, `real_service.ts`, `mock_service.ts`: `getTaxLiability(taxYear,
  profileId): Promise<TaxLiability>` mapping to `GET /api/tax/liability/:tax_year?profile_id=`
  (doc comment names the route); update the mock's `TaxInputs` handling for the two new fields.
- `frontend/src/data/mock_tax_liability.ts` (new): a synthetic fixture for mock mode, copied from
  crew 1's case F or G so the numbers are internally consistent. It does not need to match the mock
  payslips; say so in a one-line comment.
- `frontend/src/hooks/data/use_tax.ts` and `hooks/data/index.ts`: `useTaxLiability(taxYear,
  profileId)` (tag `tax-liability`, both hard deps, mirroring `useTaxSummary`).
- `frontend/src/pages/tax/liability_card.tsx` (new): the computation card. Sections: income items
  table (taxable rows, then excluded rows with an "Excluded" badge and the note, then info rows);
  the `steps` list rendered in order with amounts right-aligned and subtotal/total emphasis; the
  slices table (income type, band, amount, rate, tax); CGT line with derived vs stored headroom and
  the unavailable reason when relevant; tax paid lines; the balance in a prominent row (due or
  refund, with due date); payments on account and student loan as info callouts; warnings; a
  collapsed "Rates and allowances used" list from `parameters`; a footnote on D11 rounding and D14
  scope. Two small inputs for `tax_deducted_at_source` and `payments_on_account_paid` saved through
  the existing `api.putTaxInputs` and then reloading the liability.
- `frontend/src/pages/tax/liability_format.ts` (new, optional): pure label helpers (band names, rate
  as a percentage) with a vitest file. Crew 3 may import it read-only.
- `frontend/src/pages/Tax.tsx`: one import and one `<LiabilityCard taxYear={taxYear}
  profileId={profileId} />` line after `<ReadinessChecklist ... />`. Nothing else, so plan 31's
  year/profile URL change merges cleanly. The card takes `taxYear` and `profileId` as props and
  never reads them itself, so it works unchanged once plan 31 moves them into the URL.
- `frontend/src/lib/category_types.ts`: add the "Dividend" group (`dividend_taxable`,
  `dividend_non_taxable`, canonical `dividend_taxable`, its own colour), placed before internal
  transfer.
- `frontend/src/data/categories.ts`: optionally add "Dividends" to the Income mock list.
- `frontend/src/pages/reports/cgt/cgt_summary_card.test.tsx`: add the two new fields to its
  `TaxInputs` literal (required for `tsc`).
- `frontend/scripts/smoke_preview.mjs` step 11a: assert the computation card heading and a
  "Balance" row on `/reports/tax` on both viewports.

Done when: `npx tsc --noEmit`, `npm run build`, `npm test` pass; the smoke script prints OK for both
viewports with the new assertions; in mock mode the card shows items (taxable and excluded), every
step, the balance and the warnings; no `fetch()` outside `src/api`; no edits under `bindings/` or
`pages/tax/pdf/`.

Out of scope: any tax arithmetic in TypeScript; RSU display (the card never reads RSU data; RSU
status stays behind `rsuLinkStatusOf` in `pdf/tax_pack_data.ts` and the existing RSU table); the
year/profile URL work of plan 31; backend files.

### Crew 3: PDF page 1 (after crew 1 merges and crew 2's service method lands; rebase on the PDF coder's latest)

Owns: `frontend/src/pages/tax/pdf/tax_pack_data.ts`, `tax_pack_document.tsx`,
`tax_pack_button.tsx`, `pdf_format.ts`, and their tests.

Steps:
1. `tax_pack_button.tsx`: add `api.getTaxLiability(taxYear, profileId)` to the existing
   `Promise.all`, caught to `null` like the CGT call, and pass it to `buildTaxPack`.
2. `tax_pack_data.ts`: `TaxPackInput` gains `liability: TaxLiability | null`; `TaxPack` gains a
   `computation` section built by a pure mapper (items grouped by treatment, steps as label/amount
   pairs formatted with `fmt`, balance line, POA line, warnings). When `liability` is null, a
   `computationError` string. Liability warnings are appended to `attention`, de-duplicated.
3. `tax_pack_document.tsx`: insert a new first `<Page>` "Tax computation {taxYear}" before the
   existing page: header, the steps list, the slices table, the income items table with excluded
   rows marked, tax paid, the balance in bold, POA and student loan info lines, warnings box, and a
   short footnote (rounding and scope). Reuse the existing `styles`, `Line`, `Section` and footer.
   The existing content becomes page 2 onward, unchanged.
4. Tests: extend `tax_pack_data.test.ts` for the mapper (liability present, liability null) and
   `tax_pack_document.test.tsx` to assert the first page renders the balance text.

Done when: `npx tsc --noEmit`, `npm run build`, `npm test` pass; a PDF downloaded in mock mode has
the computation as page 1 with the same balance the Tax page card shows.

Out of scope: `Tax.tsx`, service files, the liability card, RSU logic (`rsuLinkStatusOf` and the RSU
table stay as they are), backend.

## Merge order and coordination

1. Crew 1 contract commit, then crew 2 starts. Crew 1 continues to completion.
2. Crew 2 merges its service method and card; crew 3 starts once crew 1 is complete and crew 2's
   service files are merged.
3. RSU branch (`rsu-multi-vest-link`): crew 1 touches `model.rs` only in `CategoryType` and
   `TaxInputs`/`PutTaxInputsPayload`; no crew touches `income/summary.rs`, `income_import.rs` or RSU
   types. Whoever merges second regenerates bindings with `cargo test`.
4. Plan 31: the only shared file is `Tax.tsx`, where this plan adds one import and one line.

## Checks (run once at the end, from the worktree)

Backend, from `backend/`:
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings` (CI pins 1.85: `cargo +1.85 clippy --all-targets -- -D warnings` if installed)
- `cargo test --lib liability` and `cargo test --lib tax` (fast loop)
- `cargo test --test tax_liability --test capital_gains --test income_core`
- `cargo test` (full; also regenerates bindings, then `git status` must show no unexpected binding changes)

Repo root:
- `python scripts/check_api_docs.py`
- `python scripts/check_pii.py`

Frontend, from `frontend/`:
- `npx tsc --noEmit`
- `npm run build`
- `npm test`
- with `npm run dev` running: `node scripts/smoke_preview.mjs` (both viewports OK; screenshots go to
  `.playwright-mcp/`)

Manual look (mock mode): open `/reports/tax`, pick 2025-26, read the card top to bottom against one
of the hand-worked cases, download the PDF and compare page 1's balance with the card.

## Risks and where to look hardest

- **Band ordering and nil-rate bands.** The starting rate, PSA and dividend allowance are 0% slices
  that still use band space. Getting this wrong shifts income between rates silently. Cases B, D, E
  and I exist for this; a reviewer should hand-check one.
- **PSA band choice** (step 8) depends on total taxable income including dividends; an off-by-one
  at exactly the limit flips £500 of allowance.
- **Gift Aid must extend both limits and reduce ANI** but must not reduce taxable income directly.
  Cases G, H, I.
- **`put_tax_config` family replace** changes the semantics of an existing endpoint. Check the
  existing tests still express the old guarantees and the docs say what changed.
- **Seed values.** A wrong seed row is a wrong bill that looks right. Review the seed block against
  the figures table and GOV.UK, especially the dividend rates for 2026-27 and Class 4 for 2023-24.
- **CGT helper extraction** must not change the CGT report. Existing CGT tests are the guard; the
  `state.db()` single-lock invariant (see `capital_gains.rs` header) applies to the new handler too.
- **Dividends still inside interest** until the owner creates a dividend category: the computation
  will tax them at savings rates. The warning in step 15 must be visible.
- **PAYE vs P60** (D6): a profile with only a P60 and no payslips shows £0 pay until the year-end
  adjustment is created. The warning must say exactly that.
- **ts-rs optional fields:** if the new `PutTaxInputsPayload` fields are not `#[ts(optional)]`,
  three existing CGT frontend callers stop compiling.
