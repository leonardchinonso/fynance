# CI, deploys and releases

## Workflows

- **ci.yml** runs on every push to master and every PR. Jobs: `actionlint` (when workflows change), `frontend` (tests, type check and build, uploads the bundle), `backend` (fmt, clippy and tests, needs the frontend bundle), `api-docs-coverage` (`scripts/check_api_docs.py`: every method and path in `mod.rs` must match `docs/api.html` and the OpenAPI block in `routes/docs.rs`, with query/path param names in parity), `pii-guard` (see `pii-guard.md`), `docker-dry-run` (when Docker files change; build only, no push).
- **release.yml** is manual only; see below.
- **vercel-deploy.yml** runs on push to master when `frontend/**` changes. It builds the frontend and deploys it to https://fynance-3c.vercel.app, using three GitHub repo secrets: `VERCEL_TOKEN`, `VERCEL_ORG_ID`, `VERCEL_PROJECT_ID`.

## Cutting a release

Releases are manual. Merging to master does not release anything.

1. Go to https://github.com/leonardchinonso/fynance/actions/workflows/release.yml
2. Click "Run workflow"
3. Fill in the version (e.g. `v0.2.0`), or leave blank to auto-increment the minor version from the latest tag
4. Check "Build macOS binary" and/or "Build Windows binary" if needed (uses paid Actions minutes, off by default)
5. Click "Run workflow"

The workflow tags the commit, builds the Linux binary, pushes the Docker image to GHCR with `latest` and the version tag, and creates a GitHub Release with the binaries attached.

## Renewing the Vercel token

The `VERCEL_TOKEN` secret in the GitHub repo expires **2027-05-03**. To renew:

1. Go to https://vercel.com/account/tokens
2. Create a new token scoped to `3dos-projects`, no expiry or 1 year
3. Run `gh secret set VERCEL_TOKEN --repo leonardchinonso/fynance` and paste the token when asked, so it stays out of your shell history
4. Revoke the old token from the Vercel dashboard
5. Update the expiry date here and in `CLAUDE.md`
