## CI/CD

- **ci.yml**: Runs on every push and PR to master. Jobs: `actionlint` (workflow linting), `frontend` (tsc + build + upload artifact), `backend` (clippy + tests, needs frontend artifact), `api-docs-coverage` (runs `python scripts/check_api_docs.py`: every `(method, path)` in `mod.rs` must match `docs/api.html` and the OpenAPI block in `routes/docs.rs`, with query/path param names in parity), `docker-dry-run` (build only, no push).
- **release.yml**: Manual trigger only (`workflow_dispatch`). Computes/pushes a version tag, builds Linux binary (always), macOS/Windows (opt-in), pushes Docker image to GHCR, creates GitHub Release with binaries attached.
- **vercel-deploy.yml**: Separate workflow. Runs on push to master only when `frontend/**` changes (path-filtered). Builds the frontend itself (`npm install`) and deploys to Vercel (https://fynance-3c.vercel.app) via `npx vercel deploy --prod --yes`, using three GitHub repo secrets: `VERCEL_TOKEN`, `VERCEL_ORG_ID`, `VERCEL_PROJECT_ID`.

### Vercel Token Renewal

The `VERCEL_TOKEN` secret in the GitHub repo expires **2027-05-03**. To renew:
1. Go to https://vercel.com/account/tokens
2. Create a new token scoped to `3dos-projects`, no expiry or 1 year
3. Run: `gh secret set VERCEL_TOKEN --repo leonardchinonso/fynance --body "<new_token>"`
4. Revoke the old token from the Vercel dashboard
5. Update the expiry date in this file

## Cutting a Release

Releases are manual. There is no auto-release on merge to master.

To cut a new release:
1. Go to https://github.com/leonardchinonso/fynance/actions/workflows/release.yml
2. Click "Run workflow"
3. Fill in the version (e.g. `v0.2.0`), or leave blank to auto-increment the minor version from the latest tag
4. Check "Build macOS binary" and/or "Build Windows binary" if needed (uses paid Actions minutes, off by default)
5. Click "Run workflow"

The workflow will: tag the commit, build the Linux binary, push the Docker image to GHCR with `latest` and the version tag, and create a GitHub Release with binaries attached.
