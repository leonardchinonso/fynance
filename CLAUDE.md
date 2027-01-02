# fynance: Claude Context

Before starting any work, read the design docs in `docs/design/` and the active plans in `docs/plans/` (post-V0 roadmap in `20_post_v0_plans.md`, plus any in-flight feature plans). `docs/plans/archive/` is history, not current state.
Also read `.claude/memory/MEMORY.md` if it exists, and any individual memory files it references for session-derived patterns and known pitfalls.
Do not make any changes to the code until you have 95% confidence in what you need to build. Ask me follow-up questions until you reach that confidence.

## Overview

Personal finance tracker (https://github.com/leonardchinonso/fynance): a single Rust binary that serves a REST JSON API (Axum) and an embedded React web UI on loopback, and stores everything in a per-user SQLite database. `fynance serve` opens the browser; CLI subcommands cover scripting. It imports bank statements and shows Transactions, Budget, Portfolio and Reports. External AI agents can push pre-categorized data through the API.

- `backend/`: the Rust crate (edition 2024, MSRV 1.85). Run `cargo` from here.
- `frontend/`: React 19 with React Compiler, Vite, TypeScript, Tailwind, shadcn-ui, Recharts.
- `db/sql/schema.sql`: the schema. Migrations are probe-based, in `backend/src/storage/db.rs`.

| Before you | Read |
|---|---|
| set up, configure, run or troubleshoot the app, or use the CLI | `backend/RUNNING.md` (every environment variable: `.env.example`) |
| call, add or change an API endpoint | `docs/api.html` (every route; agents can fetch the OpenAPI spec at `/api/docs`) |
| change a page, component, hook or navigation | `docs/frontend_work.md` (visual smoke test, view state in the URL) |
| cut a release, change a workflow, or renew the Vercel token (expires 2027-05-03) | `docs/ci_and_releases.md` |
| write figures or identifiers in a doc, test or fixture, or see the PII scan fail | `docs/pii-guard.md` |
| change auth, network binding or file permissions | `docs/design/05_security_isolation.md` |
| split work between agents | `docs/parallel_work.md` |

## Commands

`frontend/dist` must exist before any `cargo` command works: build the frontend once in a fresh clone or worktree.

- Build everything: `make build` (frontend first, then cargo)
- Build frontend, with type check: `cd frontend && npm run build`
- Dev backend: `cargo watch -x 'run -- serve --no-open'` (live reload)
- Dev frontend: `cd frontend && npm run dev` (HMR, proxies `/api/*` to backend)
- Test: `cargo test`; `cd frontend && npm test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt`
- Docker: `docker compose up -d --build` (local build), or `docker compose pull && docker compose up -d` (from GHCR)

Run anything that takes more than a few seconds in the background and keep working, unless the next step needs its result. Don't poll or sleep.

## Security Model

This is a single-user local app. "Multi-user" means multiple OS users on the same machine, each running their own isolated instance.

- Axum binds to `127.0.0.1` by default, and loopback requests need no auth. On any other address every API call needs a bearer token (`Authorization: Bearer fyn_...`), except `/api/docs` and `/api/health`. The check is made once at startup, in `serve.rs`, not per request.
- Docker needs `FYNANCE_HOST=0.0.0.0` for port mapping, so a token is always required there. There is no way around this: Docker's NAT means requests never appear as loopback.
- Tokens are generated locally and stored only as SHA-256 hashes.
- The database path resolves per OS user. On Unix the data directory is created with mode `0o700` and the DB file with `0o600`.
- No telemetry. The only outbound calls are statement and document parsing, sent to the LLM provider the user has configured (`backend/src/importers/provider.rs`). Add no others.

## Git Workflow

- Always create a new branch before making any changes. Never commit directly to master.
- Open a PR to merge the branch. No exceptions.
- To review another branch when the current branch has uncommitted changes, do it in a throwaway git worktree (`git worktree add <path> origin/<branch> --detach`) so the working tree is left untouched. If the current branch is clean, a plain checkout is fine. Always remove the worktree (`git worktree remove`) once the review is done — never leave review worktrees lying around.

### Validate before you commit / push

The PR is blocked from merging unless CI passes. `.github/workflows/ci.yml` is the authoritative list of checks; read it rather than assuming this list is current.

Unless the user explicitly says otherwise, before committing or pushing run the checks relevant to what changed and confirm they pass:

- Backend: `cargo fmt --check`, clippy and `cargo test`.
- Frontend: `npm test` and `npm run build`. Do not use a bare `tsc --noEmit`: it checks no files and always passes.
- A route added or renamed, or its query/path params changed (a merge that pulls in another branch's routes is the easy-to-miss case): `python scripts/check_api_docs.py`. Clippy and the tests do not cover it.
- Every change: `python scripts/check_pii.py`. This repository is public.

Then:

- If they pass, commit and push.
- If something fails: fix it inline when the fix is obvious and in scope; otherwise stop, report the failure, and propose the fix for the user to confirm before committing.
- These runs are slow, so they may be backgrounded: trigger them, then commit and push so you and the user stay unblocked. When the results land, report them: green → say so, nothing to do; red → flag it, and if you have already fixed and staged it, ask before committing/pushing the follow-up. Never silently leave a pushed branch with failing checks.

## Conventions

- **Never touch the SQLite database directly.** All reads and writes (accounts, transactions, holdings, investments, categories, etc.) go through the fynance REST API or the CLI, never raw `sqlite3`/SQL against the DB file. This applies to verification reads too (use `GET` endpoints, not direct queries). If the backend is down, restart it (`cargo run -- serve --no-open`) and go through the API rather than bypassing it via the DB.
- Filenames use underscores, not spaces
- Avoid em dashes in any written content; use commas, colons, or separate sentences instead
- Money values use `rust_decimal::Decimal`, never `f32` or `f64`
- Dates stored as ISO 8601 datetime strings (`YYYY-MM-DDTHH:MM:SS`) in SQLite; date-only imports use `T00:00:00`
- Money stored as TEXT in SQLite, parsed as `Decimal` in Rust; never store as REAL
- Return `anyhow::Result<T>` at command / route boundaries, define `thiserror` enums inside modules
- Every importer deduplicates by a stable fingerprint: the calendar date, canonical amount and account, numbered by occurrence within the import (`backend/src/util/dedupe.rs`). Build it with `Occurrences`, never by hashing raw text
- Never log raw transaction descriptions at INFO level (may leak merchant info)
- Axum handlers return `Result<Json<T>, AppError>` where `AppError` implements `IntoResponse`
- Frontend fetches through `src/api/client.ts`, never direct `fetch()` in components
- **View state lives in the URL.** Anything the user chooses on screen (filters, year, profile, tab, page, sort, wizard step) must be reconstructable from the URL. Use the shared hooks (`useUrlFilters`, `useUrlState`, `usePageSizeParam`), do not hand-roll, and make one URL write per handler: a second write in the same tick loses the first. User preferences (column visibility, theme, homepage) go in localStorage. Details: `docs/frontend_work.md`.
- **Frontend changes are not done until you have driven the UI in a browser and looked at it.** When you change the UI, update `frontend/scripts/smoke_preview.mjs` in the same PR. How: `docs/frontend_work.md`.
- All API response types are auto-generated from Rust via `ts-rs` into `frontend/src/bindings/`. Never manually edit files in that directory.
- Playwright screenshots and traces always go inside the `.playwright-mcp/` folder. Never write screenshots to the repo root or anywhere else.
- When you add, modify, or remove an API endpoint, update `docs/api.html` and the OpenAPI block in `backend/src/server/routes/docs.rs` in the same PR, following the existing endpoints. Every endpoint in the HTML is a `<section class="endpoint">` with `data-method` and `data-path` attributes. CI checks both against the routes in `mod.rs`.

### Code comments

Default to writing code that reads on its own (clear names, small functions, obvious control flow). A reader should rarely need a comment to understand *what* the code does.

- Do not add comments that restate what the code already says. No play-by-play narration, no "// loop over accounts", no describing the obvious.
- Never write comments about what you are *not* doing or *don't* need to worry about. Comment the code that exists, not the roads not taken.
- A function may have a short doc comment as a contract: one or two lines on what it does, and only if non-obvious, its inputs/outputs/errors. If the signature already makes that clear (e.g. `get_account_id`), omit it.
- Comments earn their place when they say something the code cannot: a non-local invariant the code relies on (and where it is enforced), the reason behind a surprising or non-obvious choice, a pointer to a related file/issue/spec. Prefer linking over re-explaining.
- Keep them terse. If a comment is drifting into multiple sentences explaining mechanism, the code probably needs restructuring instead.
