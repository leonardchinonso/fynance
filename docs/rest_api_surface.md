## REST API Surface (served by `fynance serve`)

Browser UI requests from localhost need no auth. Programmatic access (scripts, agents) uses bearer token auth: `Authorization: Bearer fyn_...`

```
GET    /api/transactions?month=&category=&account=&accounts=&page=&limit=   # account= single, accounts= comma-separated
GET    /api/transactions/by-category         # spending grouped by category (?start=&end=&direction=outflow|income)
GET    /api/transactions/categories
GET    /api/transactions/accounts
POST   /api/transactions/import              # typed JSON import for structured transaction data (agents, scripts)
PATCH  /api/transactions/:id                 # edit category, notes
DELETE /api/transactions/:id                 # hard-delete one transaction
DELETE /api/transactions                     # bulk hard-delete: body { ids: [...] } OR { account_id } (clear an account)
POST   /api/import                           # DEPRECATED alias of /api/transactions/import (sends Deprecation/Link headers)
POST   /api/import/csv                       # upload CSV (single file)
POST   /api/import/bulk                      # upload multiple CSVs

POST   /api/parse                            # Stage 1: extract structured txns/holdings, or payslips/P60s (tax_documents + profile_id), from uploaded CSV/PDF/images (documents stored, no records written)
GET    /api/parse/progress/:parse_id         # progress stream for an in-flight parse
POST   /api/income-records/import             # Stage 2 for tax documents: commit reviewed payslips (records) and P60s (checks)

GET    /api/documents                        # list stored source documents (provenance: ref count, orphan flag)
POST   /api/documents                        # upload standalone source document(s), deduped by content hash
GET    /api/documents/:id                    # document metadata
DELETE /api/documents/:id                    # delete (?force=true unlinks referencing rows first)
GET    /api/documents/:id/download           # stream the raw stored file bytes

GET    /api/budget/spending-grid?start=&end=&granularity=&profile_id=   # multi-month spending vs budget grid; returns { preferred_currency, rows: SpendingGridRow[] }
GET    /api/budget/:month                    # per-month budget view (effective budget + actual spend per category)
POST   /api/budget                           # set standing monthly budget: { category_id, amount } (applies every month unless overridden)
POST   /api/budget/override                  # set per-month override: { month (YYYY-MM), category_id, amount }

GET    /api/categories                       # full category tree
POST   /api/categories                       # create a category
GET    /api/categories/resolve?name=         # resolve a category name to its id
GET    /api/categories/:id
PATCH  /api/categories/:id
DELETE /api/categories/:id
GET    /api/sections                         # section mappings (Income, Bills, Spending, Irregular, Transfers)
PUT    /api/sections                         # replace section mappings

GET    /api/holdings                         # list holdings for an account (?account_id=)
GET    /api/holdings/summary                 # portfolio summary: net worth, by_asset_class, by_type, by_institution
GET    /api/holdings/history                 # net worth history over time (available/unavailable/total)
GET    /api/holdings/account-history?account_id=&start=&end=&granularity=   # per-account, per-holding value series over time
GET    /api/holdings/balances               # per-account balance history: holdings carried forward, converted into the account currency, summed
GET    /api/holdings/cash-flow              # income/spending cash flow
POST   /api/holdings/import                 # bulk import holdings
POST   /api/holdings/:account_id            # upsert holdings for one account
GET    /api/holdings/:account_id/:symbol    # value history for one holding
PATCH  /api/holdings/:account_id/:symbol    # update a single holding snapshot
DELETE /api/holdings/:account_id/:symbol    # delete a holding (?as_of= to drop one snapshot)

GET    /api/accounts
POST   /api/accounts
PATCH  /api/accounts/:id
PATCH  /api/accounts/:id/balance
DELETE /api/accounts/:id?hard=true           # delete account (soft/deactivate by default; ?hard=true removes the row). Refuses if it still has transactions/holdings.

GET    /api/profiles                         # list profiles
POST   /api/profiles                         # create a profile (accounts require an existing profile)
PATCH  /api/profiles/:id
DELETE /api/profiles/:id

GET    /api/currencies                       # list currencies + FX rates to the base currency
POST   /api/currencies
PATCH  /api/currencies/:code
DELETE /api/currencies/:code

GET    /api/investments                      # list investment events (?account_id=&symbol=&event_type=)
POST   /api/investments                      # create one investment event
POST   /api/investments/import               # bulk import investment events
PATCH  /api/investments/:id                 # update an investment event
DELETE /api/investments/:id                 # delete an investment event
GET    /api/investments/pools?as_at=         # S104 average-cost pool snapshot per symbol
GET    /api/investments/capital-gains        # UK CGT report (?tax_year=YYYY-YY | start_date=&end_date=, account_id, symbol, as_at)

GET    /api/tax/liability/:tax_year?profile_id=   # whole self-assessment bill: income tax, Class 4 NIC, CGT, less tax paid, with the working

GET    /api/pension/report?profile_id=        # tapered annual allowance per tax year: taper working, carry-forward, what is free now, pot, excluded transfer-ins
PUT    /api/pension/inputs                    # store a profile's pension income overrides for a tax year (the taper's fallback when the liability fails)

GET    /api/ingestion/checklist/:month        # per-month ingestion checklist status
POST   /api/ingestion/checklist/:month/:account_id   # mark an account complete for a month

GET    /api/docs                             # OpenAPI spec
GET    /api/health
```
