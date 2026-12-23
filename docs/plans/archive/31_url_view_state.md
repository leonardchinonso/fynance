# 31: View state in the URL: Tax page and report screens

Status: done. All seven violations are fixed on `feat/url-view-state`. PR: see the merge commit. Written 2026-11-19, re-audited 2026-12-23 against master at `c766471` (after #146, #149, #150). The as-built params are at the end; the sections above are the plan and audit as written.

## The rule

Until this plan landed there was no written "state must live in the URL" rule in `CLAUDE.md`, `docs/design/`, `docs/plans/` or `.claude/memory/`. The standard was established in code, in the shared hooks every compliant page uses:

- `frontend/src/hooks/use_page_size.ts:6-12`: the clearest statement: "Page size stored solely in a URL query param, the URL is the single source of truth (no localStorage), so an empty URL is always the default 25 and the value round-trips in shared/pinned links, exactly like the other filters."
- `frontend/src/hooks/use_url_filters.ts:126-128`: "Only the preset goes in the URL; start/end are derived at read time so bookmarks and pinned views stay evergreen."
- `frontend/src/pages/import/tax/tax_import.tsx:34-36`: "The tax-document import flow, derived from the URL like the statement flow: `/import/tax` is setup, `?entry=<id>` is the preview, `?done=1` the summary."
- `docs/plans/23_capital_gains_post_v0.md:155`: "Generated reports persist in localStorage and have their own URL (`/reports/cgt/:reportId`)."

Standard taken from these: **every piece of view state a user chooses (filter, tab, year, profile, page, sort, wizard step) is reconstructable from the URL alone; defaults are omitted from the URL; invalid values fall back to the default silently.** The rule is now codified in `CLAUDE.md` Conventions ("View state lives in the URL") so it stops being folklore.

## Violations (re-audited 2026-12-23)

All seven findings from the original audit were still present on master at the time of the re-audit. Line numbers below are those of that master.

| # | File:line | State | Lost on refresh | Back/forward | Deep link |
|---|---|---|---|---|---|
| 1 | `frontend/src/pages/Tax.tsx:46` | `taxYear` in `useState`, defaults to current year | Yes, silently reverts to current year | No history entries for year changes | Cannot link `/reports/tax?year=2024-25` |
| 2 | `frontend/src/pages/Tax.tsx:53,105-106` | `pickedProfile` in `useState`; the dropdown (only shown when the URL profile is invalid, `Tax.tsx:105`) writes only local state | Yes, falls back to localStorage/first profile; picked value never reaches the URL | No | Cannot link a taxpayer |
| 3 | `frontend/src/pages/Tax.tsx:61` | `dialog` (source / record / check / expense-mapping editor) in `useState` | Editor closes | Back button does not close the editor | Cannot link "edit record X" |
| 4 | `frontend/src/pages/reports/documents/documents_page.tsx:298-307` | `orphanFilter`, `selectedAccounts`, `search`, `page`, `sort`, `sortDir` all in `useState` (page size is already URL-backed via `usePageSizeParam("doc_limit")`) | All six reset to defaults | No | Cannot link a filtered document list |
| 5 | `frontend/src/pages/reports/cgt/cgt_filter_bar.tsx:33-36,45` | CGT filter form: period preset, start, end, profileId, band selection in `useState` | Yes, reverts to previous tax year + navbar profile | No | Cannot share "CGT for 2023-24" before generating (saved reports *do* have URLs; the filter view does not) |
| 6 | `frontend/src/pages/import/tax/tax_documents_table.tsx:74` | Expanded rows in `useState` inside the tax-import preview | Expanded rows collapse (wizard steps themselves are URL-driven) | No | Minor |
| 7 | `frontend/src/pages/import/tax/tax_import.tsx:47` | Setup-form profile pre-filled from `?profile=` but changes are not written back to the URL | Reverts to pre-fill | No | Minor |

### What #149 and #150 changed

- **#1 and #2 matter more now.** The Tax page year and profile feed the new liability card (`pages/tax/liability_card.tsx`) and the tax-pack PDF button (`pages/tax/pdf/tax_pack_button.tsx`) as props. A refresh that silently resets the year now changes which liability and which PDF pack the user is looking at. Fixing #1 and #2 in `Tax.tsx` fixes both consumers; neither holds year or profile state of its own.
- **#3 gains one more editor surface.** The RSU vest-link picker (`pages/tax/rsu_table.tsx:57`, a popover with an unsaved draft) is the same class as the editor dialogs. Treat it as out of scope for the URL (see below), but if the dialog params in step 5 are built, decide there whether it joins them.
- **No new violation was found.** The liability card's input form (`liability_card.tsx:215-218`) is unsaved form fields; the "Parameters" `<details>` disclosure is a native collapsible; the RSU alignment confirmation (`rsu_table.tsx:54`) is a transient confirm dialog.
- **#146 moved the page to `/reports/tax`.** `App.tsx` keeps a redirect from the old path that preserves the query string, so a `?year=` param survives it.

**Not violations (deliberate preferences, keep as-is):** column visibility (`transaction_table.tsx:297`, `events_history.tsx:204`, `documents_page.tsx:303`), `budget_spreadsheet.tsx:69` show-empty, homepage (`use_homepage.ts`), theme, redaction, API mode. These are per-user settings, not view state; localStorage is the established home for them. `budget.tsx:123` `selectedTxnIds` is a transient bulk-selection, out of scope. Transient form drafts and confirm dialogs (liability inputs, RSU picker and alignment prompt) are out of scope for the same reason.

**Compliant baseline to mirror:** `useUrlFilters` (`use_url_filters.ts`) drives Budget/Portfolio/Transactions/Investments; `useUrlState` (`use_url_state.ts`) is the thin many-small-params wrapper; wizard steps in `import.tsx` / `tax_import.tsx` are URL-derived.

## Fix design

Reuse the existing hooks; no new framework.

- **Tax page (`/reports/tax`)**: drop `taxYear` and `pickedProfile` `useState`. Year: `?year=2025-26` via a small `use_tax_params.ts` hook built on `useUrlState`. Profile: use `useUrlFilters().profileId / setProfileId` exactly like every other page (writes both `?profile=` and the `fynance-profile` localStorage fallback), which also fixes the dropdown hiding itself whenever a profile param is present: show it whenever `profiles.length > 1`.
- **CGT filter view**: lift the filter bar's state into `useUrlState` params: `period` (preset slug or `custom`), `start`/`end` (only when custom), `band`. Profile already flows through `useUrlFilters`. Saved-report view keeps its `/reports/cgt/:reportId` route unchanged.
- **Documents page**: params `q`, `accounts`, `state` (`all|orphaned|linked`), `page`, `sort`, `dir`; page size already uses `usePageSizeParam`. Column visibility stays localStorage.
- **Tax editor dialogs** (#3, last step, separable): `?edit=source/<id>`, `?edit=record/<source>/<id>`, `?edit=check/<source>/<id>`, `?edit=mapping/<source>`. Param restore reopens the dialog; typed-but-unsaved form fields are not restored and that is accepted.

Conventions to apply, all lifted from the existing hooks:

- **Defaults omitted**: `year` omitted = current tax year; `period` omitted = previous tax year (CGT today); `state`/`sort`/`dir` omitted = today's defaults. Keeps URLs clean and evergreen.
- **Invalid values**: validate `year` against the `YYYY-YY` shape (reuse `ukTaxYearToDates` from `api/cgt_filter_params.ts`, which already throws on malformed input). Do not reject a well-formed year just because it is missing from `yearOptions`: those options are built from loaded records and earliest-data date, so they are empty on first render and a valid deep link would be dropped while data loads. Malformed values render the default and the param is dropped on the next write (same posture as `use_page_size`'s `PAGE_SIZE_OPTIONS.includes` check). Invalid profile keeps the existing `activeIsValid` fallback (`Tax.tsx:52`).
- **Push vs replace**: user-initiated filter/year/profile changes **push** (so Back walks through them; this matches `useUrlFilters.setFilter`, which pushes). The only reason `useUrlState` currently forces `replace` (`use_url_state.ts:33`) is high-frequency writers; add an optional `{ push: true }` to `useUrlState.set` and use push for the Tax/CGT/Documents controls and dialog open (Back closes a dialog). Dialog close removes the param.

## Steps (ordered, independently shippable)

1. `useUrlState.set` gains an optional push mode (touch no caller). Unit-testable helper `resolve_tax_params(yearRaw, profiles, ...)` in `frontend/src/pages/tax/tax_params.ts` with vitest (mirror `tax_helpers.test.ts`).
2. Tax page: wire `year` param + `setProfileId`; delete the two `useState` lines; dropdown always when >1 profile. Fixes the reported refresh bug (#1, #2) and the liability card and PDF pack inherit it.
3. Documents page: URL params (#4); extract a `documents_params.ts` pure serializer/resolver + vitest.
4. CGT filter view: URL-backed filters via `useUrlState` push (#5).
5. Tax dialog params (#3), plus #6/#7 only if cheap while in the file.
6. Update `frontend/scripts/smoke_preview.mjs` (CLAUDE.md requires same-PR smoke updates): on `/reports/tax`, pick year 2024-25, reload, assert the trigger still reads 2024-25; also load the deep link cold. Add a Documents filter+reload step.

## Tests (run once, at the review gate)

- `npm run test` (vitest): new `tax_params` and `documents_params` tests covering defaults, invalid values, round-trip serialize.
- `tsc --noEmit` + `npm run build` (gating CI jobs).
- `node scripts/smoke_preview.mjs` once, desktop + mobile (covers steps 2 and 6 end-to-end).
- No backend changes; no cargo runs.

## Risks

- `profile` param is shared site-wide through `useUrlFilters` + localStorage: changing profile on Tax also changes it on Budget/Portfolio. That is the existing app-wide behaviour everywhere else; Tax should join it, not fork it.
- Push-history for filters means more Back presses to leave a page; accepted (matches Budget today).
- `useUrlState` replace-forcing change touches shared code; keep it additive and defaulted to today's behaviour so existing callers (`import.tsx` etc.) are untouched.
- CGT preflight (`cgt_report_page.tsx:73`) holds filters in state mid-error; URL-backed filters make retry-on-refresh simpler, not harder.

## As built

| Page | Param | Values | Default (omitted) |
|---|---|---|---|
| Tax (`/reports/tax`) | `year` | any `YYYY-YY` | current tax year |
| | `profile` | profile id (shared with `useUrlFilters`) | navbar or stored profile, else the first |
| | `edit` | `source/<id>`, `source/new`, `record/<source>/<id>`, `record/<source>/new`, `check/<source>`, `mapping/<source>` | no editor open |
| Documents | `q` | search text | empty |
| | `accounts` | comma-separated account ids; `__none__` is the "no account" sentinel | all accounts |
| | `state` | `orphaned`, `linked` | `all` |
| | `page` | page number | 1 |
| | `sort`, `dir` | `file` or `uploaded`; `asc` or `desc` | `uploaded`, descending (`file` ascending) |
| | `doc_limit` | page size; changing it drops `page` | 25 |
| CGT filters (`/reports/cgt`) | `period` | any `YYYY-YY`, `custom`, `as-at` | previous tax year |
| | `start`, `end` | ISO dates; both only for `custom`; `end` alone carries the `as-at` date | none |
| | `profile` | profile id | navbar or stored profile, else the first |
| Tax import preview (`/import/tax?entry=`) | `profile` | profile id | none |
| | `open` | comma-separated row indexes of expanded rows | none expanded |

Push versus replace: year, profile, CGT controls, Documents filters, sort and page, and opening an editor push history, so Back walks through them. Closing an editor, the Documents search box and `open` replace. Opening then closing an editor leaves one dead Back step on the same URL; this is accepted because the clean fix (`navigate(-1)` for an entry `openEdit` pushed) needs a guard against a dialog closing twice.

The Tax page holds its fetches until a profile exists. With no profiles, or a failed profiles request, it shows an empty state or an error with retry rather than skeletons. An editor link carries the resolved profile in the same write as `edit` when there is more than one profile, so it opens the same editor whatever profile the other browser has stored.

## What the plan got wrong or left open

- **Violation 2 (Tax profile).** The old dropdown showed when neither the URL nor the localStorage profile was valid (`activeProfileId = url || storage`), not when the URL profile was invalid. The navbar already has a profile select on the same param. The Tax select stays because Tax needs one taxpayer and the navbar offers "All profiles".
- **Violation 3 (editors).** Built as `check/<source>` (the check for the page's year), not `check/<source>/<id>`. Also `source/new` and `record/<source>/new`.
- **Violation 5 (CGT).** Decision: `band` stays out of the URL. It is a write-through input: Generate turns it into the stored `allowable_income_remaining`, and `null` (untouched) is what stops a visit overwriting the stored figure. In the URL a link, a refresh or a Back could set it unseen. It stays in component state. The `as-at` period was not mentioned in the plan and is built.
- **Profile from localStorage is not written to the URL.** A URL without `profile` resolves to the stored profile, so the same link can show a different taxpayer in another browser. This is app-wide (Budget, Portfolio, Transactions, Investments and CGT behave the same) and was left alone so Tax does not fork it; Tax editor links are the exception (above).
- **Push versus replace** is as described under As built.
- **Fetches gated.** Commit `26eadf5` holds the Tax fetches until a profile exists, so no request goes out with an empty profile id.
- **Smoke.** The smoke script has a view-state section for each of Tax year, Tax profile, the Tax editor, Documents filters, the CGT period and the tax-import profile. The optional step for tax-import `?open=` was not added.
