# fynance — Claude Context

Before starting any work, read the design docs in `docs/design/` and the active plans in `docs/plans/` (post-V0 roadmap in `20_post_v0_plans.md`, plus any in-flight feature plans). Historical context, including the original project brief, lives in `docs/plans/archive/`.
Also read `.claude/memory/MEMORY.md` if it exists, and any individual memory files it references for session-derived patterns and known pitfalls.
Do not make any changes to the code until you have 95% confidence in what you need to build. Ask me follow-up questions until you reach that confidence.

## Repo

https://github.com/leonardchinonso/fynance

Before you change how the app is put together, or add a module or crate, read `docs/architecture.md`.

## Configuration

All runtime config via environment variables (loaded from `.env` via `dotenvy`). See `.env.example` for the full list. Key variables: `FYNANCE_PORT`, `FYNANCE_DB_PATH`, `FYNANCE_HOST`, `FYNANCE_LOG_LEVEL`.

Before you run the dev server or build the backend locally, read `docs/local_dev_gotchas.md` (full guide: `backend/RUNNING.md`).

## Commands

- Build backend: `cargo build --release`
- Build frontend: `cd frontend && npm run build`
- Build everything: `make build` (frontend first, then cargo)
- Run: `cargo run --release -- <subcommand>`
- Dev backend: `cargo watch -x 'run -- serve --no-open'` (live reload)
- Dev frontend: `cd frontend && npm run dev` (HMR, proxies `/api/*` to backend)
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt`
- Binary: `./target/release/fynance`
- Docker (local build): `docker compose up -d --build`
- Docker (from GHCR): `docker compose pull && docker compose up -d`

Before you use or change a `fynance` CLI subcommand, read `docs/cli.md`.

Before you call or change a REST endpoint, read `docs/rest_api_surface.md`.

## Security Model

This is a single-user local app. "Multi-user" means multiple OS users on the same machine, each running their own isolated instance.

- Axum binds to `127.0.0.1` by default. In Docker, `FYNANCE_HOST=0.0.0.0` is required so port mapping works.
- The loopback check (`addr.ip().is_loopback()`) is set once at startup in `serve.rs`, not per-request. When non-loopback, all API calls require a bearer token.
- Database path resolves from `dirs::data_local_dir()`, per OS user.
- Data directory created with mode `0o700`; DB file `0o600` on Unix.
- No telemetry. No outbound calls from the binary. All AI processing happens in external agents that push data through the API.
- Programmatic API access uses locally-generated bearer tokens (`fyn_` prefix, SHA-256 hashed in DB).

See `docs/design/05_security_isolation.md` for details.

Before you change a CI or deploy workflow, or renew the Vercel token, read `docs/ci_and_releases.md`.

## Git Workflow

- Always create a new branch before making any changes. Never commit directly to master.
- Open a PR to merge the branch. No exceptions.
- To review another branch when the current branch has uncommitted changes, do it in a throwaway git worktree (`git worktree add <path> origin/<branch> --detach`) so the working tree is left untouched. If the current branch is clean, a plain checkout is fine. Always remove the worktree (`git worktree remove`) once the review is done — never leave review worktrees lying around.

### Validate before you commit / push

The PR is blocked from merging unless CI passes. The authoritative list of gating checks is `.github/workflows/ci.yml` (currently: frontend `tsc --noEmit` + `npm run build`; backend `cargo clippy --all-targets -- -D warnings` + `cargo test`; `api-docs-coverage` via `python scripts/check_api_docs.py`; plus actionlint / docker-dry-run when those files change). Local equivalents are in the Commands section above. Read the workflow rather than assuming the commands here are current.

Unless the user explicitly says otherwise, before committing or pushing run the checks relevant to what changed (backend changes → clippy + tests; frontend changes → tsc + build) and confirm they pass. The `api-docs-coverage` job is not exercised by clippy or tests, so when a change adds or renames a route or changes its query/path params (a merge that pulls in another branch's routes is the easy-to-miss case), also run `python scripts/check_api_docs.py` locally.

- If they pass, commit and push.
- If something fails: fix it inline when the fix is obvious and in scope; otherwise stop, report the failure, and propose the fix for the user to confirm before committing.
- These runs are slow, so they may be backgrounded: trigger them, then commit and push so you and the user stay unblocked. When the results land, report them: green → say so, nothing to do; red → flag it, and if you have already fixed and staged it, ask before committing/pushing the follow-up. Never silently leave a pushed branch with failing checks.

Before you cut a release, read `docs/ci_and_releases.md`.

Before you change frontend code that runs in the browser, read `docs/visual_smoke_testing.md`.

Before you run a long command or hand work to subagents, read `docs/parallel_work.md`.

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
- Before you add or change anything the user chooses on screen (filters, tabs, pages, sort), read `docs/url_view_state.md`.
- All API response types are auto-generated from Rust via `ts-rs` into `frontend/src/bindings/`. Never manually edit files in that directory.
- Playwright screenshots and traces always go inside the `.playwright-mcp/` folder. Never write screenshots to the repo root or anywhere else.
- When you add, modify, or remove an API endpoint, update `docs/api.html` to reflect the changes in the same PR. The HTML follows a consistent structure (see the existing endpoints for the pattern). Every endpoint is a `<section class="endpoint">` with `data-method` and `data-path` attributes. CI checks that every route in `mod.rs` has a matching `data-path` in the HTML.

Before you write a code comment, read `docs/code_comments.md`.
