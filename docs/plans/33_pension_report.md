# 33 - Pension report: allowance, carry-forward and a forecast in today's money

Status: plan written, build starting. Branch: `feat/pension-report` (worktree
`C:\w\fynance\pension-report`), off `origin/master`. Written 2026-12-23.

Public repo: synthetic figures only. Every amount in this plan, the tests, the
mock data, commits and PR text is invented. The owner's real contribution and
statement figures live in the local import journal
(`_imports/pension-history/`, outside the repo) and in no committed file.

## Read this first: what the data already is

Checked against the live API and the source statements before this plan was
written (orchestrator, 2026-12-23):

1. **The contribution history is already imported.** The pension account holds
   every regular and single premium from the provider's transaction exports
   (account opening through the current month), verified row by row: date and
   amount match, nothing is missing except four zero-value "Switch" rows (fund
   switches, no money, correctly absent). The pot is already imported as
   holdings with a current balance. **This plan therefore adds no import
   step; the data work is a verification journal plus one data fix below.**
2. **An early single premium is a transfer-in, not a contribution.** The
   first annual statement lists it under "Monies transferred in from other
   pension arrangements", and its value plus a later small single premium
   equals the statement's transfer-in total to the penny. Transfers do not
   count against the annual allowance. The two transactions get a
   `TRANSFER-IN` note (the orchestrator's data step) and the report excludes
   noted transfers from input, showing them separately.
3. **The transaction exports are complete.** Each of the three annual
   statement periods reconciles to the penny against the imported rows
   (the reconciliation table lives in the local journal, not here). Months
   with no contribution row are months with no contribution - paused or
   consolidated into a neighbouring month - not missing data. The report
   computes from what is imported and shows those months as zero; it never
   interpolates. (An earlier suspicion that the oldest exports were short was
   disproved by the reconciliation; the first count simply missed rows.)
4. **Payslip employee pension lines must not be added to input.** The
   provider's amounts are the whole money into the plan (employee side plus
   employer side). The payslip `employee_pension` figure is used only to split
   the display into employee vs employer and to derive threshold income. Adding
   it to the input would double count.

## Goal

A third card on the Reports page (next to Tax and Documents) showing, for one
profile: the annual allowance position per tax year with the high-income
taper, how much allowance is free right now including carry-forward, month by
month usage this tax year, and a forecast in today's money (real returns
after inflation) from the current pot to retirement and through drawdown, with
the tax-free cash and withdrawal tax at retirement.

## What I read

`CLAUDE.md`; plans 31 and 32; `.claude/memory/MEMORY.md` and the fingerprint,
provenance and silent-fallback entries; `backend/src/liability/` (params.rs
catalogue and resolve pattern, types.rs `TaxLiability` incl.
`adjusted_net_income` and `totals`, gather.rs employee-pension info item, the
`get_tax_liability` handler in `routes/tax.rs`); `db/sql/schema.sql`
(`tax_config` table and the `INSERT OR IGNORE` seed blocks, `tax_inputs`);
`backend/src/model.rs` (`AccountType::Pension`, `ImportTransaction`,
`ImportPayload`, `CategoryType`); `backend/src/server/routes/import_api.rs`
(the JSON import path and dedupe); `backend/src/server/mod.rs` (route block);
`backend/src/storage/db.rs` (`get_accounts`, `get_transactions`, balance
helpers); `frontend/src/pages/reports/reports_landing.tsx`;
`frontend/src/App.tsx`; `frontend/src/pages/Tax.tsx` (year/profile state,
today still `useState`); `frontend/src/hooks/use_url_state.ts` and
`use_url_filters.ts`; `frontend/src/api/service.ts` / `real_service.ts` /
`mock_service.ts` (the `getTaxLiability` pattern); `docs/plans/31` violation
audit; the live API (accounts, profiles, holdings, transactions for the
pension account, all read-only); the provider's transaction exports and the
annual statements (text extracted locally, figures kept out of the repo).

## Decisions taken (reversible unless marked)

- **D1. Pension parameters live in `tax_config` as a new `kind = 'pension'`.**
  One row per key per tax year, exactly like the `income` kind of plan 32:
  `rate_kind` carries the key, `valid_from`/`valid_to` span the year, `amount`
  or `rate` per the key. Seeded by extending the `INSERT OR IGNORE` blocks in
  `db/sql/schema.sql`, which runs on every open, so existing databases pick
  the rows up and user edits survive. `PUT /api/tax-config` is untouched: it
  validates known kinds and family-replaces within them, so pension rows are
  simply not PUT-able for now (statutory values; a follow-up can add the
  family). No `model.rs` change: `TaxConfigEntry` already carries any kind.
- **D2. Input is money into pension accounts, less noted transfers.** Pension
  input for a tax year = the sum of inflows (amount > 0) on transactions of
  accounts with `type = 'pension'` belonging to the profile, dated inside the
  year, excluding rows whose notes contain "transfer-in" or "transfer in"
  (case-insensitive). Excluded rows are listed separately in the response so
  nothing is hidden. Investment returns are not transactions (they live in
  the holdings value) and are correctly not input.
- **D3. Employee vs employer split from the payslip, never added together.**
  `input.employee` = the liability computation's `employee_pension` item for
  that year when it computed; `input.employer` = total minus employee, floored
  at zero. When the liability did not compute (no config, no payslips), both
  are null and the page shows the total only. The employee figure is never
  added to the input (see "read this first" 4).
- **D4. Adjusted and threshold income come from the liability computation,
  with user overrides.** The pension module calls the existing liability
  computation in-process for each displayed year and takes:
  - adjusted income = `totals.total_income` + pension input total +
    `gift_aid.gross` (the liability's own `adjusted_net_income` subtracts
    Gift Aid and is the wrong figure here; do not use it);
  - threshold income = `totals.total_income` - employee pension -
    `gift_aid.gross`. **The crew must verify the Gift Aid treatment (gross vs
    net) and the threshold definition against GOV.UK / the Pension Taxation
    Manual and record the source in a comment; if it differs, follow the
    source.**
  When the liability computation fails for a year, the year falls back to the
  user's overrides from `pension_inputs`; when there is no override either,
  the taper is reported as not assessed (standard allowance shown, explicit
  warning) - never a silent "no taper".
- **D5. Taper formula (Ope's spec, crew verifies against GOV.UK).** Applies
  when threshold income > the year's income threshold and adjusted income is
  above the adjusted threshold; reduction = rate x (adjusted - adjusted
  threshold), whole pounds, floored so the allowance never drops below the
  year's minimum. Same shape for every seeded year; the pre-April-2023 rules
  differed, but no displayed window year is pre-2023-24 (see D6), and the
  owner's income never approached the thresholds in 2022-23 anyway.
- **D6. Year window and seeds.** The report shows the current tax year first,
  then the three previous years, newest first (chart is oldest first). For
  2026-27 that is 2023-24 through 2026-27, and carry-forward for the current
  year draws on exactly those three previous years. Seed `pension` rows for
  2022-23 through 2026-27 (2022-23 because it is a carry-forward source when
  2025-26 is a displayed year), allowance 40000 for 2022-23 and 60000 from
  2023-24. A year with no seeded parameters renders with a null allowance and
  a warning, never a 400 and never a made-up number.
- **D7. Carry-forward is unused allowance, oldest year first.** Each year's
  carry-forward contribution = max(0, tapered allowance - input). "Free right
  now" for the current year = (sum of the previous three years' unused) +
  current allowance - current input, floored at zero. The response carries
  both the total and the per-year breakdown; the page shows the breakdown
  table and the total as the headline figure. The annual allowance charge on
  excess contributions is out of scope; when input exceeds allowance plus
  carry-forward the page says so in a warning and computes nothing.
- **D8. Pot comes from the account balances.** The report includes the
  profile's pension accounts with their latest balance (the same helper the
  accounts and portfolio endpoints use) and the total. The forecast's default
  starting pot is that total; the user can override the starting pot in the
  forecast inputs (stored in the URL, not the database).
- **D9. Forecast maths is frontend, pure and tested.** `forecast.ts` exports
  pure functions (monthly series, retirement figures, withdrawal tax) with
  vitest cases using hand-chosen round numbers. The page fetches the report
  and the current year's income-tax parameters through `GET /api/tax-config`
  (existing endpoint) for the bands; nothing tax-shaped is hard-coded in
  TypeScript except the default real return.
- **D10. Forecast inputs live in the URL** (plan 31's rule, applied from the
  start): `useUrlState` params `contrib`, `horizon` (months), `ret` (real
  return, percent), `age` (retirement age), `draw` (monthly withdrawal),
  `sp` (state pension per year), `pot` (starting pot override). Defaults are
  omitted from the URL; invalid values fall back silently to the default.
  Profile comes from `useUrlFilters` like every other page.
- **D11. Defaults.** Monthly contribution = average of the last six months of
  input for the current year (from the report's month list; the last six
  months that have data, so paused months do not drag the average to zero -
  if fewer than three months have data the default is the most recent month
  with data, and the page says which default was used). Real return 5% per
  year, shown as real (after inflation). Retirement age 67. Contribution
  horizon 120 months. Withdrawal 0 (off). State pension off.
- **D12. Withdrawal tax at retirement.** Tax-free cash = min(25% x pot at
  retirement, the year's lump-sum allowance from `tax_config`), taken as a
  lump and removed from the pot. The remaining pot is drawn down; annual
  withdrawals are taxed as income against the current year's bands (personal
  allowance first, then basic/higher/additional limits and rates from
  `tax_config`), with any state pension consuming the personal allowance
  first. The page states the assumptions: bands frozen at the current year's
  values, no sequence-of-returns modelling, drawdown stops when the pot
  reaches zero.
- **D13. New code lives in new files.** Backend: `backend/src/pension/` (new
  module), `backend/src/server/routes/pension.rs` (new). Frontend:
  `frontend/src/pages/reports/pension/` (new), `hooks/data/use_pension.ts`
  (new), `data/mock_pension_report.ts` (new). Shared files get additive
  edits only: `server/mod.rs` (route lines), `db.rs` (new query functions at
  the end of the impl), `schema.sql` (seed rows and one new table),
  `routes/docs.rs` + `docs/api.html` (new endpoint sections), `App.tsx` (one
  import, one route), `reports_landing.tsx` (one card), the three api service
  files (one method each), `hooks/data/index.ts` (one export),
  `smoke_preview.mjs` (one appended step), `CLAUDE.md` (two REST lines),
  `docs/plans/README.md` (one row). This keeps the in-flight URL-state and
  tax-page chats' files untouched apart from the append points.
- **D14. Scope limits, stated on the page:** England/Wales/NI; the taper uses
  the current formula for all seeded years; carry-forward is shown but the
  excess-contribution charge is not computed; relief-at-source arrangements
  outside a pension account are not modelled; the forecast is a real-terms
  illustration, not advice.

## Statutory figures to seed (`kind = 'pension'`)

| key | kind | 2022-23 | 2023-24 | 2024-25 | 2025-26 | 2026-27 |
|---|---|---|---|---|---|---|
| `pension_annual_allowance` | amount | 40000 | 60000 | 60000 | 60000 | 60000 |
| `pension_taper_threshold_income` | amount | 200000 | 200000 | 200000 | 200000 | 200000 |
| `pension_taper_threshold_adjusted` | amount | 260000 | 260000 | 260000 | 260000 | 260000 |
| `pension_taper_rate` | rate | 0.5 | 0.5 | 0.5 | 0.5 | 0.5 |
| `pension_taper_minimum_allowance` | amount | 10000 | 10000 | 10000 | 10000 | 10000 |
| `pension_lump_sum_allowance` | amount | 268275 | 268275 | 268275 | 268275 | 268275 |

How sure I am: the 60000-from-2023-24 allowance and the 200000/260000/1-for-2/
10000 taper are the owner's own statement and match my reading of the current
rules; the 268275 maximum tax-free cash is the standing figure since 2024-25
(and the 25% of the old lifetime allowance before that). **The crew verifies
every row against GOV.UK ("Pension input periods and the annual allowance",
"Tax-free cash") and the HMRC Pension Taxation Manual, and records the source
URLs in a comment above the seed block**, the way plan 32's crew did. The
2022-23 taper rows are seeded for completeness only (D6).

## The computation (crew 1 implements exactly this)

Per displayed year, in the preferred currency (the liability summary already
converts):

1. **Params** from `tax_config` `kind = 'pension'` for the year (same resolve
   pattern as `liability/params.rs`: latest `valid_from` wins, missing keys
   named in a warning, year renders with nulls).
2. **Input** per D2: inflows on the profile's pension-account transactions in
   the year, grouped by month (`YYYY-MM`), transfers excluded and listed.
3. **Income figures** per D4: liability computation when it succeeds; else
   overrides; else not-assessed warning.
4. **Taper** per D5: `reduction = floor(rate x max(0, adjusted - adjusted
   threshold))` when threshold income exceeds the income threshold, else 0;
   `tapered = max(minimum, allowance - reduction)`; `unused = max(0, tapered
   - input)`.
5. **Carry-forward** per D7.
6. **Warnings**: parameters missing; income not assessed; input exceeds
   allowance plus carry-forward (charge not computed); liability computation
   failed for the year (name the reason); months with no contribution inside
   the current year when the year has any (the export gaps, honestly shown).

## Response contract (`PensionReport`, ts-rs exported, money as decimal strings)

Crew 1 pushes this as a contract commit (types plus regenerated bindings)
before the logic, so crew 2 can code against it. Field names are binding;
crew 1 may add fields, not rename.

```
PensionReport {
  profile_id, currency, current_tax_year, generated_at,
  lump_sum_allowance,                          // string, current year config
  pot: { value, as_of,
         accounts: [{ account_id, name, value, currency }] } | null,
  years: [PensionYearReport],                  // current year first, then
                                               // previous three, newest first
  available_now: { this_year_unused, carry_forward, total },
  excluded_transfers: { total, rows: [{ date, amount, note }] },
  warnings: [string]
}

PensionYearReport {
  tax_year,
  allowance,                                   // standard, string|null
  tapered_allowance,                           // string|null
  taper: { applies: bool,
           threshold_income: string|null, adjusted_income: string|null,
           income_source: liability|user|none,
           reduction },                        // string, "0" when not applied
  input: { total, employee: string|null, employer: string|null,
           months: [{ month, amount }] },      // months oldest first,
                                               // current year only has entries
                                               // for months with data plus
                                               // zero months up to today
  unused,                                      // string|null
  carry_forward_from: [{ tax_year, unused }],  // previous three years, oldest
                                               // first; unused string|null
  carry_forward_available                      // string, sum of the above
}
```

`PUT /api/pension/inputs` body `{ profile_id, tax_year, adjusted_income?,
threshold_income? }` (null clears an override); response is the stored row.
New table:

```
pension_inputs (
  profile_id TEXT NOT NULL REFERENCES profiles(id),
  tax_year   TEXT NOT NULL,
  adjusted_income  TEXT,   -- Decimal string, user-entered; NULL = not set
  threshold_income TEXT,   -- Decimal string, user-entered; NULL = not set
  updated_at TEXT NOT NULL DEFAULT (...),
  PRIMARY KEY (profile_id, tax_year)
);
```

in `schema.sql` (`CREATE TABLE IF NOT EXISTS`, picked up on every open; no
probe migration needed for a new table).

Errors: 400 `missing_profile_id`, 400 `profile_not_found` (reuse the
liability handler's pattern). Missing pension parameters never 400 (D6).

## Parts (two crews, disjoint files, run one at a time)

### Crew 1: backend (starts first, finishes before crew 2 starts)

Owns:
- `backend/src/pension/` (new): `mod.rs`, `params.rs` (catalogue, resolve -
  mirror `liability/params.rs`), `compute.rs` (pure: taper, carry-forward,
  monthly aggregation, retirement-free of DB), `gather.rs` (DB: pension
  account transactions by type+profile+window, overrides, pot balances,
  liability reuse), `types.rs` (`PensionReport` + parts, `#[derive(TS)]`).
- `backend/src/lib.rs`: one `pub mod pension;`.
- `backend/src/storage/db.rs`: new functions at the end of the impl - pension
  inflows by account type and profile within a date window (with notes, so
  gather can exclude transfers), `pension_inputs` get/put, and the pot via
  the existing balances helper over `get_accounts`.
- `db/sql/schema.sql`: `pension_inputs` table; the `pension` seed rows with
  the source-URL comment; the `tax_config` header comment gains the fourth
  kind.
- `backend/src/server/routes/pension.rs` (new): `get_pension_report`,
  `put_pension_inputs`.
- `backend/src/server/mod.rs`: the two routes.
- `backend/src/server/routes/docs.rs`, `docs/api.html`: the new endpoints
  (query param `profile_id`; the PUT body schema).
- `CLAUDE.md` REST list: two lines. `docs/plans/README.md`: the row for 33.
- `backend/tests/pension_report.rs` (new, pattern of `tests/tax_liability.rs`):
  400 without profile, 400 unknown profile, 200 for a synthetic profile with
  pension-account transactions imported through the API: assert the year
  window order, input totals excluding a noted transfer, carry-forward sums,
  the not-assessed warning when income is unknown, and the override path.
- `frontend/src/bindings/*`: regenerated by `cargo test`, never hand-edited.

Unit tests in `pension/compute.rs` (hand-built params unless stated; all
figures invented, chosen to round exactly):

| case | inputs | expected |
|---|---|---|
| A. no taper | allowance 60000; TI 150000; ANI 180000; input 24000 | reduction 0; unused 36000 |
| B. taper applies | allowance 60000; TI 210000; ANI 300000; input 24000 | reduction 20000; tapered 40000; unused 16000 |
| C. taper floor | TI 210000; ANI 400000 | reduction 70000; tapered 10000 (floor) |
| D. rounding | ANI 260001 | reduction 0 (floor of 0.5) |
| E. carry-forward | prior years unused 10000, 0, 5000; current allowance 60000; input 50000 | free now 25000 |
| F. over-contribution | input 80000 vs allowance 60000 + carry 15000 | unused 0; warning present; free now 0 |
| G. transfer exclusion | inflows 20000 + noted transfer 36000 | input 20000; excluded total 36000 |
| H. missing params | year without pension rows | nulls + warning, no error |
| I. income from liability | totals 250000; input 24000 | adjusted 274000 (= T + input); threshold 250000 (= T; corrected per s228ZA, see the amendment below); taper applies: reduction 7000, tapered 53000 |
| J. override wins | liability fails; override ANI 270000, TI 205000 | source user; taper applies |

Integration test: synthetic profile, one pension account, transactions via
`POST /api/transactions/import` (dedupe means a re-run is safe), one row
noted as a transfer; assert the report's input excludes it and `pot` reads
the account balance after a holdings upsert.

Done when: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test` green (bindings regenerated, `git status` shows only expected
binding changes); `python scripts/check_api_docs.py` passes; existing tax and
CGT tests pass untouched.

Out of scope: any frontend file except generated bindings; `routes/tax.rs`;
`PUT /api/tax-config`; the excess-contribution charge; Scottish rates.

### Crew 2: frontend (after crew 1's contract commit; service methods may be
written against the contract before the endpoint is live)

Owns:
- `frontend/src/pages/reports/pension/` (new): `pension_page.tsx` (layout,
  profile from `useUrlFilters`, forecast params from `useUrlState`, warning
  list), `allowance_card.tsx` (the headline "free right now" figure; the
  per-year table: allowance, tapered allowance with the taper working on
  hover/expand, income source, input with employee/employer split, unused,
  carry-forward from; the current-year month-by-month chart: bars per month,
  cumulative line against tapered allowance and against total available),
  `forecast_card.tsx` (inputs: monthly contribution, horizon in months shown
  as years+months, real return %, retirement age, monthly withdrawal, state
  pension per year, starting pot override - all URL-backed; the pot chart
  over accumulation and drawdown with a retirement marker; the retirement
  summary: pot at retirement, tax-free cash capped by the lump-sum allowance,
  annual withdrawal tax at the current bands with the effective rate),
  `forecast.ts` (pure: monthly series, phase boundaries, retirement figures,
  withdrawal tax slicing against fetched band params; no fetches inside),
  `forecast.test.ts` (hand-built cases: accumulation only, contributions stop
  before retirement, drawdown to zero, tax-free cash cap, withdrawal tax
  across bands, state pension consuming the allowance).
- `frontend/src/data/mock_pension_report.ts` (new): synthetic fixture for
  mock mode, internally consistent with the forecast defaults.
- `frontend/src/api/service.ts`, `real_service.ts`, `mock_service.ts`:
  `getPensionReport(profileId)`, `putPensionInputs(body)` (doc comments name
  the routes).
- `frontend/src/hooks/data/use_pension.ts` (new) + `hooks/data/index.ts`
  export.
- `frontend/src/pages/reports/reports_landing.tsx`: the third card.
- `frontend/src/App.tsx`: one lazy import and one `/reports/pension` route.
- `frontend/scripts/smoke_preview.mjs`: appended step - open
  `/reports/pension?profile=...`, assert the page heading and the "free
  right now" figure in mock mode, both viewports; set one forecast param,
  reload, assert it survived (URL state).

Done when: `npx tsc --noEmit`, `npm run build`, `npm test` pass; the smoke
script prints OK for both viewports; in mock mode the page shows the year
table, both charts and the retirement summary; a cold deep link with forecast
params renders the same forecast; no `fetch()` outside `src/api`; no edits
under `bindings/` or `pages/tax/`.

Out of scope: backend files; `Tax.tsx`; the URL-state chat's files; tax
arithmetic outside `forecast.ts`'s tested pure functions.

## Merge order and coordination

1. Crew 1 contract commit, then crew 2 may start against the bindings; crew 1
   continues to completion. One coder at a time (local model slot).
2. Rebase on `origin/master` before merge: the URL-state and tax-page chats
   are landing changes to `App.tsx`, `Tax.tsx`, `smoke_preview.mjs`,
   `routes/docs.rs`, `docs/api.html` and the `schema.sql` seed block. All my
   edits are additive appends; conflicts resolve by keeping both sides.
3. No other chat touches `backend/src/pension/`,
   `routes/pension.rs`, `pages/reports/pension/` or
   `data/mock_pension_report.ts`.

## Checks (run once, at the review gate, from the worktree)

Backend, from `backend/`:
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test` (full; regenerates bindings)
- `cargo test --test pension_report`

Repo root:
- `python scripts/check_api_docs.py`
- `python scripts/check_pii.py`

Frontend, from `frontend/`:
- `npx tsc --noEmit`
- `npm run build`
- `npm test`
- with `npm run dev` running: `node scripts/smoke_preview.mjs` (both
  viewports OK; screenshots to `.playwright-mcp/`)

Manual look (mock mode): `/reports/pension` reads top to bottom; move a
forecast slider, reload, confirm the URL restored it; deep-link cold.

## The data work (orchestrator, alongside the build, not code)

1. PATCH the two transfer-in transactions' notes to the `TRANSFER-IN` marker
   (wording per D2), through `PATCH /api/transactions/:id`. Reversible: the
   notes are editable and the journal records the before/after.
2. A Python script under `_imports/pension-history/` writes:
   `before.json` (the account's transactions, already captured), the PATCH
   results, `after.json`, and `journal.json` with: sources checked, the row-by-row
   match against both exports, the statement reconciliation table (real
   figures live only there), the marked transfer ids, and the created-ids list
   (empty: the history predates this chat).
3. The final report to the owner confirms the history reconciles with all
   three annual statements to the penny and names the transfer-in marking.

## Risks and where to look hardest

- **The taper definition.** Threshold vs adjusted income, the Gift Aid
  treatment, and the pre-2023 formula are the parts most likely to be
  mis-remembered. Crew 1 verifies against GOV.UK and the Pension Taxation
  Manual and records sources; the figures are config, so a correction is a
  seed edit, not a rewrite.
- **Double counting the employee side.** The payslip figure must never be
  added to input (D3); case I and the integration test guard it.
- **The transfer exclusion is note-based.** It is visible and editable; the
  response lists excluded rows so a mis-note shows up as a wrong excluded
  list, not silence. If it ever misbehaves, the follow-up is a dedicated
  category type, not a silent tweak.
- **Months with no contribution.** The report shows them as zero months in
  the chart, never interpolates. The statement reconciliation in the local
  journal is the proof the data is complete.
- **Seed rows are law.** A wrong seed is a wrong allowance that looks right;
  the crew checks every row against GOV.UK and the test asserts one key per
  year.
- **`cargo test` in a fresh worktree rebuilds the whole dependency tree** -
  background it, first thing.

## Amendment (2026-12-23, post-review fix pass)

- **B1: threshold income corrected; D4's sketch is superseded.** Per FA 2004
  s228ZA(4)-(5): threshold income is net income less relief-at-source
  contributions with post-2015 salary sacrifice added back; adjusted income is
  net income plus the pension input; gift aid features in neither figure.
  Net-pay taxable pay already excludes the employee contribution, so it is not
  deducted again. Case I becomes threshold 250000 / adjusted 274000 on totals
  250000 with input 24000 (reduction 7000, tapered 53000), and the integration
  test asserts threshold 100000 for a payslip with taxable pay 100000. Relief
  at source and salary sacrifice are not adjusted for, and where a payslip
  carries no taxable-pay line (pay falls back to gross) net-pay contributions
  sit inside total income; the scope note and the API docs say so.
- **S5: retirement marker.** The forecast takes an optional current-age URL
  param (`now`, omitted when unset): with it the marker sits at
  (retirement age - now) x 12 months, contributions run to
  min(horizon, marker) and the pot grows untouched to the marker; without it
  the marker stays at the horizon month, labelled "Retirement (month N)" with
  no age claim. Drawdown runs from the pot after the tax-free cash comes out
  (the D12 correction), and the monthly rate is (1 + r)^(1/12) - 1.
- Also in the fix pass: B2 (a complete user override wins over the liability;
  the liability counts as computed only when the year has employment or
  self-employment income; otherwise the year is not assessed with the reason
  named), S1 (a CGT or income config payload no longer deletes the year's
  pension rows) and S2 (a year's excess over its own tapered allowance
  consumes earlier years' unused, and a year counts as a carry-forward source
  only with pension account activity in or before it).