## Visual smoke testing (frontend)

`tsc` and `cargo test` verify code correctness; they don't catch UI regressions, render-loop crashes, or broken navigation. When you change frontend code that runs in the browser — pages, components, hooks, navigation — you need to actually drive the UI and look at it.

There are two ways to do this. Either is fine; pick whichever fits the change.

**Option 1: Re-use / extend the existing smoke script.**

`frontend/scripts/smoke_preview.mjs` is a headless Playwright script that walks the import → parse → preview → commit flow in mock mode, on both desktop (1440×900) and mobile (390×844) viewports, and writes screenshots to `.playwright-mcp/`. To run it: make sure the dev server is up (`cd frontend && npm run dev`), then `cd frontend && node scripts/smoke_preview.mjs`. It prints `[<view>] OK` per viewport when green, or dumps the failing locator otherwise. Add steps to this script when you add new UI surfaces — it doubles as a regression check for future changes.

**Option 2: Drive Playwright MCP directly.**

If you have the Playwright MCP tools available, use them to navigate, click, screenshot, and inspect console output ad-hoc. Useful when iterating on a single screen or debugging a specific interaction (e.g. a render loop only triggered by a category dropdown selection — the smoke script won't see that unless you teach it to).

**Either way:**

- Always capture screenshots to `.playwright-mcp/` (already enforced by `.gitignore`-style conventions; never write to the repo root or `frontend/`).
- Watch the page console output. `Maximum update depth exceeded`, uncontrolled-to-controlled warnings, and silent JSON serialization failures are all real bugs that only show up in the browser.
- If a smoke run uncovers a new bug class, extend the script so future changes are caught automatically.
- **When you change the UI, update the smoke script in the same PR.** It locates elements by visible text, role, and `data-slot` attributes — renames, removed flow steps, and reshaped layouts all break it silently (you'll see `waitFor: Timeout` rather than a useful error). Concretely: if you rename a button label the script references, change a route segment it navigates to, remove a step in the wizard, or add a new UI surface worth a regression check, edit `frontend/scripts/smoke_preview.mjs` alongside the UI change. Selectors live there are: heading text on each step, the "Parsing strategy" card and its Mode/Agent labels, the file `<input type=file>`, the **Confidence** column header, the CostTag `<button.tabular-nums>` with a currency symbol, the tooltip table at `[data-slot=tooltip-content] table`, and the Recent imports section.

`tsc --noEmit` + `npm run build` are necessary but not sufficient for frontend work. They tell you the code compiles; they don't tell you the feature works.
