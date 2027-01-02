# Running the fynance Backend

This document covers everything you need to build, configure, and run the fynance Rust backend from scratch. It is intended as the single reference for development setup, day-to-day usage, and common workflows.

## Prerequisites

| Tool                     | Minimum version | Install                                |
| ------------------------ | --------------- | -------------------------------------- |
| Rust toolchain           | 1.85 (MSRV)     | `curl https://sh.rustup.rs -sSf \| sh` |
| `cargo`                  | ships with Rust | —                                      |
| `cargo-watch` (optional) | any             | `cargo install cargo-watch`            |
| Node.js + npm            | 24 (matches CI)  | [nodejs.org](https://nodejs.org/) — needed to build `frontend/dist`, which `cargo` embeds into the binary at compile time (see warning below) |

No other system dependencies are required. The SQLite library is bundled via the `rusqlite` `bundled` feature and compiled into the binary automatically. The React frontend is compiled and embedded in the binary via `include_dir!`.

> **⚠️ `frontend/dist` must exist before ANY `cargo` command in `backend/` (build, test, clippy, run, `cargo watch`, …).** `frontend/dist` is gitignored, so a fresh clone or a fresh worktree does not have it, and the embed in `static_files.rs` runs at *compile* time, not at runtime. Every bare `cargo build`/`cargo test`/`cargo clippy` will fail with the proc-macro panic below until you run `cd frontend && npm run build` once (or `make build` from the repo root). This is expected — it is not a broken repo. See [Troubleshooting](#troubleshooting) below for the exact error and fix.

> **Note on `cargo` and PATH:** on some machines/shells `cargo` is not on `PATH` even though the toolchain is installed via rustup. If `cargo: command not found`, use the absolute path instead: `~/.cargo/bin/cargo build`, etc.

## Project layout

```
fynance/
├── backend/          # Rust crate (this document lives here)
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs
│   │   ├── lib.rs
│   │   ├── cli.rs            # Clap argument definitions
│   │   ├── model.rs          # Domain types (Transaction, Account, BankFormat, …)
│   │   ├── util.rs           # Shared helpers (fingerprint, parse_date, parse_amount)
│   │   ├── commands/         # One file per CLI subcommand
│   │   │   ├── serve.rs      # HTTP server startup and browser launch
│   │   │   ├── token.rs      # Token create / list / revoke
│   │   │   └── (others)      # account, import, stats, budget
│   │   ├── importers/        # CSV import pipeline
│   │   │   ├── mod.rs        # Importer trait + get_importer
│   │   │   ├── csv_importer.rs
│   │   │   ├── llm_parser.rs # LLM-based statement parser
│   │   │   └── unified.rs    # UnifiedStatementRow schema
│   │   ├── server/           # Axum HTTP server
│   │   │   ├── mod.rs        # Server setup, middleware wiring
│   │   │   ├── auth.rs       # Loopback-trust bearer token auth middleware
│   │   │   ├── error.rs      # Error type implementing IntoResponse
│   │   │   ├── state.rs      # Shared server state (Db)
│   │   │   ├── static_files.rs # Embedded React bundle serving
│   │   │   └── routes/
│   │   │       ├── mod.rs    # Router setup
│   │   │       ├── health.rs # GET /health
│   │   │       ├── docs.rs   # GET /api/docs (OpenAPI 3.1 spec)
│   │   │       └── (accounts, transactions, budget, holdings, investments, parse, …)
│   │   └── storage/          # SQLite persistence (Db type)
│   ├── config/
│   │   ├── categories.yaml   # Spending category taxonomy
│   │   └── prompts/
│   │       └── statement_parser.txt  # LLM system prompt (embedded at compile time)
│   └── tests/                # Integration tests + fixtures
├── db/
│   └── sql/
│       ├── schema.sql        # Full schema, run on every Db::open (idempotent)
│       └── migrations/       # Additive ALTER TABLE migrations run once on startup
├── .env.example              # All supported env vars with documentation
└── Makefile                  # Convenience targets (see below)
```

## Quick start

```bash
# 1. Clone and enter the repo
git clone https://github.com/leonardchinonso/fynance.git
cd fynance

# 2. Copy the example env file and fill in your values
cp .env.example .env
$EDITOR .env

# 3. Build the release binary (frontend must be built first for the embedded UI)
make build           # builds frontend then cargo --release
# or, backend only:
cd backend && cargo build --release

# 4. Run
./backend/target/release/fynance --help
```

## Configuration

All runtime configuration is done via environment variables. The binary loads `.env` from the current working directory automatically on startup (via `dotenvy`). Every variable has a sensible default so you only need to set the ones you actually want to change.

| Variable                         | Default                     | Description                                                                             |
| -------------------------------- | --------------------------- | --------------------------------------------------------------------------------------- |
| `FYNANCE_DB_PATH`                | OS data dir (see below)     | Full path to the SQLite database file                                                   |
| `FYNANCE_PORT`                   | `7433`                      | HTTP server port                                                                        |
| `FYNANCE_HOST`                   | `127.0.0.1`                 | HTTP bind address. Set to `0.0.0.0` in Docker                                           |
| `FYNANCE_LOG_LEVEL`              | `info`                      | Log verbosity: `trace`, `debug`, `info`, `warn`, `error`. Also respected via `RUST_LOG` |
| `FYNANCE_LOG_FORMAT`             | `plain`                     | `plain` or `json` (one JSON object per line, spans included). Colours only when the log stream is a terminal |
| `FYNANCE_ANTHROPIC_TIMEOUT_SECS` | `300`                       | Total time allowed for one Anthropic request, in seconds. Raise it for very large uploads |
| `FYNANCE_ANTHROPIC_API_KEY`      | —                           | Anthropic Console API key for LLM parsing (`fynance import` / `/api/parse`). Pay-per-token. One of this or the OAuth token is required to import |
| `FYNANCE_CLAUDE_CODE_OAUTH_TOKEN`| —                           | Claude Pro/Max subscription token (`claude setup-token`). Preferred over the API key when both are set; the API key is the fallback              |
| `FYNANCE_IMPORT_LLM_MODEL`       | `claude-sonnet-5-5`         | Claude model used by the CSV/statement parser (Haiku can be set to cut cost)            |
| `FYNANCE_IMPORT_MIN_DETECT_CONF` | `0.80`                      | File-level confidence threshold. Import fails hard below this                           |
| `FYNANCE_IMPORT_MIN_ROW_CONF`    | `0.70`                      | Row-level confidence threshold. Rows below this are skipped with a warning              |
| `FYNANCE_PARSE_PDF_MODEL`        | `claude-sonnet-5-5`         | More capable model for PDF/visual document parsing in `/api/parse`                     |
| `FYNANCE_PARSE_PROVIDER`         | `anthropic`                 | LLM provider for `/api/parse` and import: `anthropic` (default), `openai`, or `gemini` (OpenAI/Gemini keys live in `.env.example`) |
| `FYNANCE_OPENAI_BASE_URL`        | `https://api.openai.com/v1` | Base URL for the `openai` provider. Point it at any OpenAI-compatible server (e.g. a local llama.cpp server at `http://127.0.0.1:8080/v1`). When set, `FYNANCE_OPENAI_API_KEY` is optional and no Authorization header is sent without it |
| `FYNANCE_OPENAI_TIMEOUT_SECS`    | `300`                       | Per-request timeout for the `openai` provider. Raise it for slow local models          |
| `FYNANCE_OPENAI_TOOL_CHOICE`     | `required`                  | How the extraction tool call is requested: `required`, `function` (named-tool object), or `auto` |
| `FYNANCE_OPENAI_MAX_TOKENS`      | `16384`                     | Output token cap per chat call. `0` omits the field; local servers often set `64000`   |
| `FYNANCE_OPENAI_TEMPERATURE`     | unset (nothing sent)        | Sampling temperature. Unset because some OpenAI reasoning models reject a non-default value |
| `FYNANCE_OPENAI_EXTRA_BODY`      | unset                       | JSON object merged into every chat request last (server-specific knobs). Reserved keys are rejected at startup |
| `FYNANCE_OPENAI_STREAM`          | `true`                      | Stream chat responses (parse progress + clean cancellation). `false` uses the non-streaming path |
| `FYNANCE_OPENAI_PDF_MODE`        | `both`                      | How PDFs reach the `openai` provider: `both` (text + page images), `images`, `text`, or `native` |
| `FYNANCE_OPENAI_PDF_MAX_PAGES`   | `50`                        | Max PDF pages in one parse call, counted across all PDFs in the call                   |
| `FYNANCE_PDF_EXTRACT_CMD`        | unset                       | Path to the external pdf-extract tool executable (or a wrapper script). Required for PDF uploads unless `FYNANCE_OPENAI_PDF_MODE=native` |
| `FYNANCE_PDF_EXTRACT_ARGS`       | unset (none)                | Extra tool arguments as a JSON array of strings, e.g. `["--dpi","150"]`                |
| `FYNANCE_PDF_EXTRACT_TIMEOUT_SECS` | `120`                     | Timeout per pdf-extract tool run                                                       |
| `FYNANCE_PARSE_DUMP_DIR`         | unset (off)                 | Opt-in: write each unified parse's raw model output (personal financial data) to this directory |
| `FYNANCE_PROFILE_ALIASES`        | unset                       | Names as printed on statements, `profile_id:Name\|Other Spelling;profile_id:Name`; lets `/api/parse` treat money to another household member as a transfer |

### Default database path

The binary resolves the database path from the OS-native data directory:

| OS      | Default path                                       |
| ------- | -------------------------------------------------- |
| macOS   | `~/Library/Application Support/fynance/fynance.db` |
| Linux   | `~/.local/share/fynance/fynance.db`                |
| Windows | `%LOCALAPPDATA%\fynance\fynance.db`                |

Override with `--db <path>` (CLI flag) or `FYNANCE_DB_PATH` (env var). The CLI flag takes precedence.

The parent directory is created with mode `0700` and the database file with mode `0600` on Unix so that other OS users on the same machine cannot read another user's transactions.

## Database setup

There is no separate migration step. The database is created and initialized automatically the first time you run any `fynance` command:

1. `Db::open` runs `db/sql/schema.sql` (all `CREATE TABLE IF NOT EXISTS` statements, fully idempotent).
2. `Db::open` then runs each migration in `db/sql/migrations/` once, guarded by a `PRAGMA table_info` check so that re-running the binary never double-applies a migration.

You do not need to do anything special to set up the database.

## HTTP Server and API

The server is started with `fynance serve`. It runs on `127.0.0.1:7433` by default and serves:

- Embedded React UI at `/` and `/app/*`
- Health check at `GET /health`
- OpenAPI documentation at `GET /api/docs` (machine-readable schema for agents)
- API routes at `/api/*` (accounts, transactions, budget, holdings, investments, parse, documents, and more)

### Authentication

Use `FYNANCE_HOST=0.0.0.0` (or set in `.env`) to bind to a non-loopback address (Docker, network access). In this case, all requests require bearer token authentication:

```bash
# Browser will be prompted to auth, or use curl:
curl -H "Authorization: Bearer fyn_abc123..." http://0.0.0.0:7433/api/health
```

See the `token create` / `token list` / `token revoke` commands above for token management.

## CLI subcommands

All subcommands accept a global `--db <path>` flag to override the default database location.

### `fynance serve`

Start the local Axum HTTP server and open the browser UI.

```bash
fynance serve
fynance serve --port 8080
fynance serve --no-open      # skip auto-opening the browser
```

The server binds to `127.0.0.1` by default (loopback only). The compiled React frontend is embedded in the binary via `include_dir!` and served as static files; no separate frontend process is needed in production.

#### Authentication

The server uses a **loopback-trust auth model**:

- **Loopback access** (from `127.0.0.1`): No authentication required. The browser UI is served and all API routes are accessible without a token.
- **Non-loopback access** (Docker, remote, `0.0.0.0`): Requires bearer token auth. All API requests must include `Authorization: Bearer fyn_<token>` header.

Browser requests are automatically trusted when the server is on loopback. Programmatic access (scripts, external agents) uses tokens generated with `fynance token create`. The full API is documented in machine-readable form at `GET /api/docs` (OpenAPI 3.1 schema with embedded category taxonomy).

### `fynance token`

Manage API bearer tokens for programmatic access.

```bash
# Generate a new token
fynance token create --name my-agent

# List all active tokens
fynance token list

# Revoke a token by name
fynance token revoke --name my-agent
```

Tokens are generated as random strings (prefix `fyn_`) and stored as SHA-256 hashes in the database. The plaintext token is only shown once at creation time. Use `token list` to see which tokens are active; use `token revoke` to invalidate a token without deleting it (it remains in the DB but is marked revoked).

### `fynance profile`

Profiles are the logical owners that accounts belong to (e.g. `personal`, `joint`). An account requires at least one existing profile, so create profiles before accounts.

```bash
# Create a profile
fynance profile add --id personal --name "Personal"

# List all profiles
fynance profile list

# Delete a profile (refuses if any account still references it)
fynance profile delete personal
```

### `fynance account`

Register and inspect accounts. An account must exist before transactions can be imported into it.

```bash
# Register a new account (or update an existing one). --profile is required and
# the profile must already exist (create one via the web UI or POST /api/profiles).
fynance account add \
  --id monzo-current \
  --name "Monzo Current Account" \
  --institution Monzo \
  --type checking \
  --currency GBP \
  --profile personal

# Supported account types: checking, savings, investment, credit, cash, pension

# Record a balance snapshot (also updates the portfolio_snapshots table)
fynance account set-balance monzo-current 2491.70 --date 2026-03-31

# List all registered accounts
fynance account list

# Delete an account (refuses if it still has transactions or holdings).
# Soft-delete (deactivate) by default; --hard removes the row.
fynance account delete monzo-current
fynance account delete monzo-current --hard
```

### `fynance transaction`

Permanently delete transactions (hard delete).

```bash
# Delete specific transactions by id
fynance transaction delete <id> <id> ...

# Delete every transaction for an account (e.g. to clear it before deleting the account)
fynance transaction delete --account monzo-current
```

### `fynance import`

Import a CSV bank statement (or a directory of CSVs) into the database. Requires an Anthropic credential (`FYNANCE_ANTHROPIC_API_KEY` or `FYNANCE_CLAUDE_CODE_OAUTH_TOKEN`).

```bash
# Single file
fynance import ~/Downloads/monzo-march.csv --account monzo-current

# Entire directory (all *.csv files, sorted alphabetically)
fynance import ~/Downloads/statements/ --account monzo-current
```

The import pipeline:

1. Reads the file to a string.
2. Sends it to the Anthropic API using the system prompt in `backend/config/prompts/statement_parser.txt`.
3. Receives a structured `ParsedStatement` (bank name, confidence, and one `UnifiedStatementRow` per transaction).
4. Applies two confidence gates:
   - **File-level**: if `detection_confidence` < `FYNANCE_IMPORT_MIN_DETECT_CONF` (default 0.80), the import fails hard with an error.
   - **Row-level**: rows with `row_confidence` < `FYNANCE_IMPORT_MIN_ROW_CONF` (default 0.70) are skipped with a warning; the rest of the file continues.
5. Fingerprints each accepted row (`sha256(datetime, amount, account_id)`; description is deliberately excluded so the same transaction imported via different channels still dedupes) and inserts it with `INSERT OR IGNORE`, so re-importing the same file is always idempotent.

Output example:

```
monzo-march.csv: 42 new, 0 duplicates [monzo (97%)]
Totals: 42 new, 0 duplicates across 42 rows
```

### `fynance stats`

Print a quick summary of what is in the database.

```bash
fynance stats
```

Output example:

```
Total: 126 transactions (2026-01-01 to 2026-03-31)
  monzo-current: 84 (2026-01-01..2026-03-31) | uncategorized: 12
  revolut-main:  42 (2026-02-01..2026-03-31) | uncategorized: 3
```

### `fynance budget`

Set and inspect monthly budget targets.

```bash
# Set a category budget for a month
fynance budget set --month 2026-03 --category Groceries --amount 400

# View all budgets set for a month
fynance budget status --month 2026-03
```

Budget categories should match those in `backend/config/categories.yaml`. The full taxonomy is a two-level hierarchy: `Parent: Child` strings such as `Food: Groceries` or `Transport: Public Transit`.

## Imports on a local OpenAI-compatible server

The `openai` provider (`FYNANCE_PARSE_PROVIDER=openai`) works with any server that speaks the OpenAI chat completions API (`/v1/chat/completions`), for example a local llama.cpp `llama-server` running a vision model. No cloud account is needed: when `FYNANCE_OPENAI_BASE_URL` points at such a server, `FYNANCE_OPENAI_API_KEY` is optional and no Authorization header is sent without one.

### Server flags and capabilities

- Run the server with `--jinja` so it handles tool calls. Fynance extracts data through a forced tool call (`FYNANCE_OPENAI_TOOL_CHOICE` defaults to `required`).
- Run a vision model with `--mmproj <file>` so it can read images, including the PDF page images Fynance sends.
- Give the server enough context for page images: 50 PDF pages at about 150 DPI come to roughly 80k to 120k prompt tokens. Raise the server's context size or lower `FYNANCE_OPENAI_PDF_MAX_PAGES`.
- A single-slot server (one request at a time, llama.cpp's default) runs imports one at a time. Concurrent parse requests wait or fail; run them sequentially.

### Example env

```bash
FYNANCE_PARSE_PROVIDER=openai
FYNANCE_OPENAI_BASE_URL=http://127.0.0.1:8080/v1
FYNANCE_OPENAI_PDF_MODEL=<model id>
FYNANCE_OPENAI_MAX_TOKENS=64000
FYNANCE_OPENAI_TIMEOUT_SECS=1800
FYNANCE_OPENAI_TEMPERATURE=0
FYNANCE_OPENAI_EXTRA_BODY={"chat_template_kwargs":{"enable_thinking":false}}
```

On a local server that serves a single model, set both `FYNANCE_OPENAI_PDF_MODEL` and `FYNANCE_OPENAI_TEXT_MODEL` to the model id that server reports: default unified-mode parse calls use the `PDF_MODEL` tier, split-mode text calls use `TEXT_MODEL`. The `EXTRA_BODY` above turns thinking off on Qwen-style chat templates; drop or change it for other servers.

### PDFs and the external pdf-extract tool

By default (`FYNANCE_OPENAI_PDF_MODE=both`) Fynance does not read PDFs itself. It runs the external `pdf-extract` tool (its own project, not bundled with Fynance), which converts a PDF into per-page text plus PNG page images:

```bash
$FYNANCE_PDF_EXTRACT_CMD <input.pdf> --out <dir> [$FYNANCE_PDF_EXTRACT_ARGS...]
```

Modes:

- `both` (default): the page text plus the page image for every page.
- `images`: page images only.
- `text`: the text layer, falling back to the image on pages with no text layer (scanned pages).
- `native`: send the PDF itself as a file part. No tool needed, but it works only on servers that accept PDFs.

Installing and pointing at the tool:

- Windows: install the tool so its command is on `PATH`, or set `FYNANCE_PDF_EXTRACT_CMD` to the full path of its executable, or to a `.cmd`/`.bat` wrapper around it.
- Linux: install the tool and set `FYNANCE_PDF_EXTRACT_CMD` to its command name (or full path).
- Docker: the image does not include the tool. Bind-mount a folder that holds it into the container and set `FYNANCE_PDF_EXTRACT_CMD` to its path inside the container.

`FYNANCE_PDF_EXTRACT_ARGS` passes extra tool flags (for example a lower DPI for large scans) and `FYNANCE_PDF_EXTRACT_TIMEOUT_SECS` caps each tool run. If a PDF upload fails with error code `provider_not_supported`, the tool is not configured or cannot be found: set `FYNANCE_PDF_EXTRACT_CMD`, or switch to `FYNANCE_OPENAI_PDF_MODE=native`.

For debugging parses, `FYNANCE_PARSE_DUMP_DIR` writes each unified call's raw model output to a directory. The dumps contain your actual financial data, so leave it off unless you need it.

## Makefile targets

Run from the project root (`fynance/`, not `fynance/backend/`):

```bash
make build          # Build frontend then backend (release)
make dev-backend    # Live-reload backend with cargo-watch (requires cargo-watch)
make dev-frontend   # Vite HMR dev server for the frontend
make test           # Run all backend tests
make lint           # cargo clippy --all-targets -- -D warnings
make fmt            # cargo fmt
make clean          # Remove build artifacts and frontend dist
```

## Running tests

```bash
cd backend

# All tests (unit + integration), no API key needed
cargo test

# With output from passing tests
cargo test -- --nocapture

# Live smoke test against the real Anthropic API (requires FYNANCE_ANTHROPIC_API_KEY)
FYNANCE_ANTHROPIC_API_KEY=<your-key> cargo test -- --ignored
```

The integration tests in `tests/import_csv.rs` use `MockStatementParser` seeded from JSON fixtures in `tests/fixtures/*.expected.json`, so they run without a network connection or API key. The `#[ignore]` live smoke test in `tests/llm_parser_live.rs` is the only test that hits the real API.

The `tests/server_smoke.rs` contains smoke tests for the HTTP server, including auth middleware and static file serving. These run without special configuration.

## Development workflow

### Backend only (no frontend changes)

```bash
cd backend

# Iterate quickly with live reload (for serve or any subcommand)
cargo watch -x 'run -- serve --no-open'

# Or test a single subcommand directly (no live reload)
cargo run -- stats
cargo run -- import ~/Downloads/monzo.csv --account monzo-current

# Access the server at http://localhost:7433 or via API:
curl http://localhost:7433/api/docs  # OpenAPI schema
curl http://localhost:7433/health     # Health check
```

### Full stack (backend + frontend)

```bash
# Terminal 1: backend with live reload
make dev-backend

# Terminal 2: frontend with HMR (proxies /api/* to the backend)
make dev-frontend
```

The Vite dev server proxies all `/api/*` requests to the backend so the frontend can be developed with hot module replacement while talking to a real (or seeded) backend.

### Keeping the dev server alive

- Never pipe the dev server through a sink like `head`/`tail` (e.g. `cargo run -- serve | head -20`). When the sink exits it closes the pipe and the `fynance` process dies with it, which looks identical to a silent startup crash. Run it in the background into a log file and `grep` the log instead.
- On Windows, a full `cargo test` or `cargo build` cannot relink `backend/target/debug/fynance.exe` while a `cargo run -- serve` instance is using it ("failed to remove file"). While the server is up, validate with `cargo clippy` and `cargo test --lib` (neither relinks the running binary) and restart the server only at deliberate checkpoints.

### Adjusting the LLM import prompt

The system prompt is pinned in the repo at `backend/config/prompts/statement_parser.txt` and embedded at compile time via `include_str!`. To change it:

1. Edit `backend/config/prompts/statement_parser.txt`.
2. Recompile (`cargo build`).
3. Validate the change manually with the live smoke test:
   ```bash
   FYNANCE_ANTHROPIC_API_KEY=<key> cargo test -- --ignored
   ```

### API Documentation for Agents

External agents access the API at `GET /api/docs`. The OpenAPI 3.1 schema includes:

- All endpoint definitions with request/response schemas
- The full spending category taxonomy (two-level hierarchy: `Parent: Child`)
- Bearer token authentication requirements
- Examples for each endpoint

Agents should read this schema on startup or at each session to stay in sync with the running server. The category taxonomy is embedded in the spec so agents always know the valid categories without a separate configuration request.

Sample fetch:

```bash
curl http://localhost:7433/api/docs | jq '.components.schemas.Category'
```

## Logging

Log output goes to standard output and is controlled by `FYNANCE_LOG_LEVEL` (or `RUST_LOG` for full `tracing` filter syntax).

`fynance serve` logs one `req route= method= status= ms= bytes_in=` line per request (health checks and static files at `debug`), a `parse_done` or `parse_failed` line per `/api/parse` with stage timings, and an `import_done` or `import_failed` line per import endpoint with lock-wait and database time. When the subscription token falls back to the API key it logs `provider_fallback from=subscription to=api_key`. Set `FYNANCE_LOG_FORMAT=json` for machine-readable output.

```bash
docker logs --since 1h fynance 2>&1 | grep -E 'parse_done|parse_failed|import_done|import_failed|req '
```

```bash
# More verbose
FYNANCE_LOG_LEVEL=debug fynance import ~/Downloads/monzo.csv --account monzo-current

# Trace all SQL and HTTP
RUST_LOG=fynance=trace fynance serve
```

Per the security conventions in `CLAUDE.md`, raw transaction descriptions are never logged at INFO level. The LLM request/response payload is logged at DEBUG only, and the response preview is truncated to 300 bytes.

## Troubleshooting

### `error: proc macro panicked` at `static_files.rs:14`, `"...frontend/dist" is not a directory`

This is the most common first-build failure on a fresh clone or worktree. The full error looks like:

```
error: proc macro panicked
  --> src\server\static_files.rs:14:32
   |
14 | static FRONTEND_DIR: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../frontend/dist");
   |                                ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = help: message: "<path>/backend/../frontend/dist" is not a directory

error: could not compile `fynance` (lib) due to 1 previous error
```

**Cause:** `static_files.rs` embeds the compiled React app into the binary at *compile* time via `include_dir!`, so it needs `frontend/dist` to physically exist on disk before `cargo` runs. `frontend/dist` is a build output and is gitignored (see `.gitignore`), so it is absent from every fresh `git clone` or `git worktree add` until the frontend has been built at least once. This is not a broken repo or a missing dependency — it is a build-ordering prerequisite that CI always satisfies for you (it builds the frontend before every backend job) but a fresh local checkout has not yet.

**Fix:** build the frontend once, then any `cargo` command works normally:

```bash
cd frontend && npm install && npm run build
cd ../backend && cargo build   # or cargo test, cargo clippy, cargo watch, etc.
```

Or from the repo root: `make build` (builds frontend then a release backend build). You only need to repeat the frontend build when frontend source changes — `frontend/dist` persists on disk (it is gitignored, not deleted) across backend rebuilds until you run `make clean` or delete it yourself.

**If you already created `frontend/dist` empty** (e.g. a bare `mkdir` to get past the panic above) and only *afterwards* ran `npm run build`: the proc-macro panic is gone, but `server_smoke::unknown_path_falls_back_to_embedded_index_html` will still fail. `include_dir!` embeds whatever was on disk at compile time and does not track `frontend/dist`'s contents as a build dependency, so cargo has no reason to recompile — the binary still embeds the empty directory it saw the first time. Force a recompile with `touch backend/src/server/static_files.rs` and rebuild; that test names this exact cause if you hit it.

### `FYNANCE_ANTHROPIC_API_KEY is not set`

The import command requires an Anthropic API key. Add it to your `.env` file:

```
FYNANCE_ANTHROPIC_API_KEY=sk-ant-...
```

Get a key from [console.anthropic.com](https://console.anthropic.com/).

### `LLM detection confidence X.XX is below threshold 0.80`

The file you are trying to import does not look like a bank statement to the LLM. Check that:

- You are passing the right file (not a shopping list or an invoice).
- The file is a plain CSV, not an OFX, PDF, or QFX.

If you are testing with a real bank CSV and the threshold is too strict, lower it temporarily:

```bash
FYNANCE_IMPORT_MIN_DETECT_CONF=0.60 fynance import file.csv --account my-account
```

### `could not resolve OS data directory`

This happens in minimal container environments without a proper home directory. Set `FYNANCE_DB_PATH` explicitly:

```bash
FYNANCE_DB_PATH=/data/fynance.db fynance serve
```

### Port already in use

Change the port with `--port` or `FYNANCE_PORT`:

```bash
fynance serve --port 8080
# or
FYNANCE_PORT=8080 fynance serve
```

### Database is locked

The binary uses WAL journal mode. Only one writer is allowed at a time, but multiple readers are fine. If you see lock errors, make sure you do not have two instances of `fynance serve` running against the same database file.

### Authentication errors: `missing or invalid bearer token`

This happens when you bind to a non-loopback address (Docker, remote network, `0.0.0.0`). The server requires bearer token auth in this case.

Generate a token:
```bash
fynance token create --name my-api
```

Use it in API requests:
```bash
curl -H "Authorization: Bearer fyn_abc123..." http://0.0.0.0:7433/api/health
```

For loopback-only access, no token is needed. The default `FYNANCE_HOST=127.0.0.1` requires no auth.

### Remote access in Docker

If you are running the server inside a container:

1. Set `FYNANCE_HOST=0.0.0.0` in the `.env` file (or as a build argument).
2. Generate an API token with `fynance token create`.
3. Pass the token in all API requests: `Authorization: Bearer fyn_...`.

The server will still open the browser on container startup, but that URL is only accessible from the container host (port mapping).
