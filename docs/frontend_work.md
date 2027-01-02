# Frontend work

Read this before changing a page, component, hook or navigation.

## Visual smoke testing

The build and the unit tests tell you the code compiles and behaves. They do not catch UI regressions, render-loop crashes, or broken navigation. When you change frontend code that runs in the browser, drive the UI and look at it, in one of two ways.

**Option 1: re-use or extend the smoke script.** `frontend/scripts/smoke_preview.mjs` is a headless Playwright script that walks the import, parse, preview and commit flow in mock mode, on desktop (1440x900) and mobile (390x844) viewports, and writes screenshots to `.playwright-mcp/`. Start the dev server (`cd frontend && npm run dev`), then run `cd frontend && node scripts/smoke_preview.mjs`. It prints `[<view>] OK` per viewport when green, or dumps the failing locator otherwise. Add steps when you add new UI surfaces: it doubles as a regression check.

**Option 2: drive Playwright MCP directly,** if you have those tools: navigate, click, screenshot, and inspect console output. Useful when iterating on a single screen or debugging a specific interaction, such as a render loop only triggered by a category dropdown selection, which the script won't see unless you teach it to.

**Either way:**

- Always capture screenshots to `.playwright-mcp/`, never to the repo root or `frontend/`.
- Watch the page console output. `Maximum update depth exceeded`, uncontrolled-to-controlled warnings, and silent JSON serialization failures are real bugs that only show up in the browser.
- If a smoke run uncovers a new bug class, extend the script so future changes are caught automatically.
- **When you change the UI, update the smoke script in the same PR.** It locates elements by visible text, role, and `data-slot` attributes, so renames, removed flow steps and reshaped layouts break it with a `waitFor: Timeout` rather than a useful error. Edit it when you rename a button label it references, change a route segment it navigates to, remove a wizard step, or add a UI surface worth a regression check. Its selectors include the heading text on each step, the file `<input type=file>`, the **Confidence** column header, the CostTag `<button.tabular-nums>` with a currency symbol, and the tooltip table at `[data-slot=tooltip-content] table`.

## View state lives in the URL

Anything the user chooses on screen (filters, year, profile, tab, page, sort, wizard step) must be reconstructable from the URL (path segment or query param), so a refresh, back/forward or a shared link restores it.

- Omit params at their default to keep URLs clean. Invalid values fall back to the default silently.
- Use the shared hooks, do not hand-roll: `useUrlFilters` (date-range/preset pages), `useUrlState` (many-small-params pages), `usePageSizeParam` (page sizes).
- Preferences that belong to the user rather than the view (column visibility, theme, homepage) go in localStorage instead.
- Make one URL write per handler. react-router's `setSearchParams` does not queue functional updaters, so a `useUrlFilters` write and a `useUrlState().set` in the same tick lose the first.
- Use `set(updates, { push: true })` for user-chosen controls.

The param reference for the Tax, Documents, CGT and tax-import pages is the "As built" section of `docs/plans/archive/31_url_view_state.md`.
