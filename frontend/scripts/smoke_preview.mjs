/**
 * Smoke test for the import → parse → preview review flow.
 * Drives the UI in mock mode (no real backend calls).
 *
 * Run from the `frontend` directory:
 *   node scripts/smoke_preview.mjs
 *
 * Screenshots are written to a dated run folder under ../.playwright-mcp/,
 * e.g. ../.playwright-mcp/smoke_preview_2026-06-14/ . Set SMOKE_RUN to
 * override the folder name.
 */
import { chromium } from "playwright"
import { mkdirSync } from "node:fs"
import { resolve } from "node:path"

const BASE = process.env.SMOKE_BASE || "http://localhost:5173"
const RUN = process.env.SMOKE_RUN || `smoke_preview_${new Date().toISOString().slice(0, 10)}`
const OUT = resolve(process.cwd(), "..", ".playwright-mcp", RUN)
mkdirSync(OUT, { recursive: true })

async function shot(page, name) {
  await page.screenshot({ path: `${OUT}/${name}.png`, fullPage: true })
}

// View state in the URL: each section drives a control, checks the URL gained
// (or dropped) its param, then proves a reload, Back/Forward or a cold deep link
// lands on the same view. Failures are collected per section so one broken param
// does not hide the others; main() fails the run when any were collected.
const viewStateFailures = []
const YEAR_TEXT = /^\s*\d{4}-\d{2}\s*$/
const TAX_YEAR = "2024-25"
// The mock's profile ids are their lowercased names; each owns one employer.
const EMPLOYER_OF = { Alex: "Employer A", Sam: "Employer B" }

function paramOf(page, name) {
  return new URL(page.url()).searchParams.get(name)
}

async function waitParam(page, name, want) {
  try {
    await page.waitForURL((url) => url.searchParams.get(name) === want, { timeout: 5000 })
  } catch {
    throw new Error(`expected ?${name}=${want ?? "(absent)"}, URL is ${page.url()}`)
  }
}

async function viewStateSection(page, label, name, run) {
  try {
    await run()
    console.log(`[${label}] view state, ${name}: OK`)
  } catch (err) {
    const message = `[${label}] view state, ${name}: FAILED: ${String(err.message).split("\n")[0]}`
    console.log(message)
    viewStateFailures.push(message)
    await shot(page, `preview_${label}_15_FAILED_${name.replace(/\W+/g, "_")}`).catch(() => {})
  }
}

async function withColdPage(ctx, url, run) {
  const cold = await ctx.newPage()
  try {
    await cold.goto(url, { waitUntil: "domcontentloaded" })
    await run(cold)
  } finally {
    await cold.close()
  }
}

const mainOf = (page) => page.getByRole("main")
// The trigger whose visible label is `text` (a string matches the whole label).
const triggerReading = (page, text) =>
  mainOf(page)
    .locator("[data-slot='select-trigger']")
    .filter({ has: page.getByText(text, typeof text === "string" ? { exact: true } : undefined) })
    .first()
const labelOf = async (trigger) => (await trigger.locator("span").first().innerText()).trim()

async function openTaxPage(page) {
  await page.evaluate(() => localStorage.removeItem("fynance-profile"))
  await page.goto(`${BASE}/reports/tax`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^tax$/i }).waitFor({ timeout: 15000 })
}

async function pickTaxYear(page, optionName) {
  await triggerReading(page, YEAR_TEXT).click()
  await page.getByRole("option", { name: optionName, exact: true }).click()
}

async function checkTaxYear(ctx, page, label) {
  await openTaxPage(page)
  const currentYear = await labelOf(triggerReading(page, YEAR_TEXT))
  if (currentYear === TAX_YEAR) throw new Error(`the current tax year is ${TAX_YEAR}; pick another target year`)
  if (paramOf(page, "year") !== null) throw new Error(`current tax year should leave ?year= out, URL is ${page.url()}`)

  await pickTaxYear(page, TAX_YEAR)
  await waitParam(page, "year", TAX_YEAR)
  await triggerReading(page, TAX_YEAR).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_15a_tax_year_picked`)

  await page.reload({ waitUntil: "domcontentloaded" })
  await triggerReading(page, TAX_YEAR).waitFor({ timeout: 15000 })
  await page.getByText("2024-04-06 to 2025-04-05").waitFor({ timeout: 5000 })
  await waitParam(page, "year", TAX_YEAR)
  await shot(page, `preview_${label}_15b_tax_year_reloaded`)

  await withColdPage(ctx, `${BASE}/reports/tax?year=${TAX_YEAR}`, async (cold) => {
    await triggerReading(cold, TAX_YEAR).waitFor({ timeout: 15000 })
    await cold.getByText("2024-04-06 to 2025-04-05").waitFor({ timeout: 5000 })
  })

  await page.goBack()
  await waitParam(page, "year", null)
  await triggerReading(page, currentYear).waitFor({ timeout: 15000 })
  await page.goForward()
  await waitParam(page, "year", TAX_YEAR)
  await triggerReading(page, TAX_YEAR).waitFor({ timeout: 15000 })

  await pickTaxYear(page, `${currentYear} (current)`)
  await waitParam(page, "year", null)
  await triggerReading(page, currentYear).waitFor({ timeout: 5000 })
}

async function checkTaxProfile(page, label) {
  await openTaxPage(page)
  const profileTrigger = () => mainOf(page).getByRole("combobox", { name: /taxpayer profile/i })
  await profileTrigger().waitFor({ timeout: 15000 })
  const first = await labelOf(profileTrigger())
  const other = first === "Sam" ? "Alex" : "Sam"
  if (paramOf(page, "profile") !== null) throw new Error(`no profile picked yet, URL is ${page.url()}`)

  await profileTrigger().click()
  await page.getByRole("option", { name: other, exact: true }).click()
  await waitParam(page, "profile", other.toLowerCase())
  await page.getByText(EMPLOYER_OF[other]).first().waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_15c_tax_profile_picked`)

  await page.reload({ waitUntil: "domcontentloaded" })
  await profileTrigger().filter({ hasText: other }).waitFor({ timeout: 15000 })
  await page.getByText(EMPLOYER_OF[other]).first().waitFor({ timeout: 15000 })
  await waitParam(page, "profile", other.toLowerCase())

  // Year and profile are separate params; picking one must not wipe the other.
  await pickTaxYear(page, TAX_YEAR)
  await waitParam(page, "year", TAX_YEAR)
  await waitParam(page, "profile", other.toLowerCase())
  await page.reload({ waitUntil: "domcontentloaded" })
  await triggerReading(page, TAX_YEAR).waitFor({ timeout: 15000 })
  await profileTrigger().filter({ hasText: other }).waitFor({ timeout: 15000 })
  await shot(page, `preview_${label}_15d_tax_year_and_profile_reloaded`)
}

async function checkTaxEditor(ctx, page, label) {
  await openTaxPage(page)
  const dialog = page.getByRole("dialog")
  const openSourceEditor = async () => {
    await page.getByRole("button", { name: "Add income source", exact: true }).first().click()
    await waitParam(page, "edit", "source/new")
    await dialog.getByText("Add income source").first().waitFor({ timeout: 5000 })
  }

  await openSourceEditor()
  await shot(page, `preview_${label}_15e_tax_editor_open`)
  await page.reload({ waitUntil: "domcontentloaded" })
  await dialog.getByText("Add income source").first().waitFor({ timeout: 15000 })
  await waitParam(page, "edit", "source/new")
  await shot(page, `preview_${label}_15f_tax_editor_reloaded`)

  await page.goBack()
  await waitParam(page, "edit", null)
  await dialog.waitFor({ state: "hidden", timeout: 5000 })

  await openSourceEditor()
  await dialog.getByRole("button", { name: /^cancel$/i }).click()
  await waitParam(page, "edit", null)
  await dialog.waitFor({ state: "hidden", timeout: 5000 })

  await withColdPage(ctx, `${BASE}/reports/tax?edit=check/mock_src_employer_a`, async (cold) => {
    await cold.getByRole("dialog").getByText(/for Employer A/).waitFor({ timeout: 15000 })
    await cold.keyboard.press("Escape")
    await waitParam(cold, "edit", null)
  })

  await withColdPage(ctx, `${BASE}/reports/tax?edit=record/no_such_source/new`, async (cold) => {
    await cold.getByRole("heading", { name: /^tax$/i }).waitFor({ timeout: 15000 })
    await waitParam(cold, "edit", null)
    if ((await cold.getByRole("dialog").count()) !== 0) throw new Error("a dialog opened for an unknown source")
  })
}

async function checkDocumentsFilters(page, label) {
  const monzo = "monzo_may_2026.csv"
  const orphan = "t212_positions_draft.csv"
  const firstRow = page.locator("tbody tr").first()
  const search = page.getByPlaceholder("Search documents...")

  await page.goto(`${BASE}/reports/documents`, { waitUntil: "domcontentloaded" })
  await page.getByText(monzo).waitFor({ timeout: 15000 })

  // Ascending is the File column's natural direction, so only `sort` is written.
  await page.getByRole("button", { name: "Sort by File" }).click()
  await waitParam(page, "sort", "file")
  if (paramOf(page, "dir") !== null) throw new Error(`file ascending should leave ?dir= out, URL is ${page.url()}`)
  await page.getByRole("button", { name: "Sort by File" }).click()
  await waitParam(page, "dir", "desc")
  await firstRow.filter({ hasText: orphan }).waitFor({ timeout: 5000 })

  await page.reload({ waitUntil: "domcontentloaded" })
  await firstRow.filter({ hasText: orphan }).waitFor({ timeout: 15000 })
  await waitParam(page, "sort", "file")
  await waitParam(page, "dir", "desc")

  await triggerReading(page, /^\s*All\s*$/).click()
  await page.getByRole("option", { name: "Orphaned only", exact: true }).click()
  await waitParam(page, "state", "orphaned")
  await shot(page, `preview_${label}_15g_documents_filtered`)

  await page.reload({ waitUntil: "domcontentloaded" })
  await triggerReading(page, "Orphaned only").waitFor({ timeout: 15000 })
  await page.getByText(orphan).waitFor({ timeout: 15000 })
  if ((await page.getByText(monzo).count()) !== 0) throw new Error("reload lost the orphaned filter: the linked file is listed")
  await waitParam(page, "sort", "file")
  await waitParam(page, "dir", "desc")
  await shot(page, `preview_${label}_15h_documents_filtered_reloaded`)

  await page.goBack()
  await waitParam(page, "state", null)
  await page.getByText(monzo).waitFor({ timeout: 15000 })
  await waitParam(page, "dir", "desc")

  await search.fill("monzo")
  await waitParam(page, "q", "monzo")
  await page.reload({ waitUntil: "domcontentloaded" })
  await page.getByText(monzo).waitFor({ timeout: 15000 })
  if ((await search.inputValue()) !== "monzo") throw new Error("reload lost the search text in the box")
  if ((await page.getByText(orphan).count()) !== 0) throw new Error("reload lost the search: the other file is listed")
  await shot(page, `preview_${label}_15i_documents_search_reloaded`)

  await page.getByRole("button", { name: /^clear filters$/i }).click()
  await waitParam(page, "q", null)
  await page.getByText(orphan).waitFor({ timeout: 5000 })
  if ((await search.inputValue()) !== "") throw new Error("Clear filters left text in the search box")
}

async function checkCgtPeriod(ctx, page, label) {
  const anyPeriod = /Tax Year|Custom range|As at a date/

  await page.goto(`${BASE}/reports/cgt`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /capital gains tax report/i }).waitFor({ timeout: 15000 })
  const defaultLabel = await labelOf(triggerReading(page, anyPeriod))
  if (paramOf(page, "period") !== null) throw new Error(`default period should leave ?period= out, URL is ${page.url()}`)
  const target = defaultLabel.startsWith("2023-24") ? "2022-23" : "2023-24"

  await triggerReading(page, anyPeriod).click()
  await page.getByRole("option", { name: `${target} Tax Year`, exact: true }).click()
  await waitParam(page, "period", target)
  await triggerReading(page, `${target} Tax Year`).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_15j_cgt_period_picked`)

  await page.reload({ waitUntil: "domcontentloaded" })
  await triggerReading(page, `${target} Tax Year`).waitFor({ timeout: 15000 })
  await waitParam(page, "period", target)
  await shot(page, `preview_${label}_15k_cgt_period_reloaded`)

  await page.goBack()
  await waitParam(page, "period", null)
  await triggerReading(page, defaultLabel).waitFor({ timeout: 15000 })

  await withColdPage(ctx, `${BASE}/reports/cgt?period=custom&start=2024-06-01&end=2024-09-30`, async (cold) => {
    await triggerReading(cold, "Custom range").waitFor({ timeout: 15000 })
    await cold.getByText("2024-06-01").waitFor({ timeout: 5000 })
    await cold.getByText("2024-09-30").waitFor({ timeout: 5000 })
  })
}

async function checkTaxImportProfile(page, label) {
  const profileSelect = () => mainOf(page).getByRole("combobox", { name: /^profile$/i })

  await page.goto(`${BASE}/import/tax`, { waitUntil: "domcontentloaded" })
  await profileSelect().waitFor({ timeout: 15000 })
  if (paramOf(page, "profile") !== null) throw new Error(`no profile picked yet, URL is ${page.url()}`)

  await profileSelect().click()
  await page.getByRole("option", { name: "Sam", exact: true }).click()
  await waitParam(page, "profile", "sam")
  await mainOf(page).getByText(/drop files here/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_15l_tax_import_profile_picked`)

  await page.reload({ waitUntil: "domcontentloaded" })
  await mainOf(page).getByText(/drop files here/i).waitFor({ timeout: 15000 })
  await mainOf(page).getByRole("combobox").filter({ hasText: "Sam" }).waitFor({ timeout: 5000 })
  await waitParam(page, "profile", "sam")
}

async function checkViewStateSurvivesRefresh(ctx, page, label) {
  await viewStateSection(page, label, "tax year", () => checkTaxYear(ctx, page, label))
  await viewStateSection(page, label, "tax profile", () => checkTaxProfile(page, label))
  await viewStateSection(page, label, "tax editor dialog", () => checkTaxEditor(ctx, page, label))
  await viewStateSection(page, label, "documents filters", () => checkDocumentsFilters(page, label))
  await viewStateSection(page, label, "cgt period", () => checkCgtPeriod(ctx, page, label))
  await viewStateSection(page, label, "tax import profile", () => checkTaxImportProfile(page, label))
}

async function runView(browser, view) {
  const label = `${view.name}_${view.theme}`
  const ctx = await browser.newContext({
    viewport: view.viewport,
    deviceScaleFactor: 1,
    // Match the app's `prefers-color-scheme` to the theme we're testing so
    // CSS media queries and the theme hook's `system` fallback agree.
    colorScheme: view.theme,
  })
  await ctx.addInitScript((theme) => {
    localStorage.setItem("fynance-api-mode", "mock")
    localStorage.setItem("fynance-theme", theme)
  }, view.theme)
  const page = await ctx.newPage()
  page.on("pageerror", (err) => console.log(`[${label}] page error:`, err))
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      console.log(`[${label}] console error:`, msg.text())
    }
  })

  // 1. Land on the import page (landing screen with two cards).
  await page.goto(`${BASE}/import`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^import$/i }).waitFor({ timeout: 15000 })
  await shot(page, `preview_${label}_1_landing`)

  // 2. Click the "Import to specific account" card.
  await page.getByRole("button", { name: /import to specific account/i }).click()
  await page.getByRole("heading", { name: /select account/i }).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_1b_account_select`)

  // 3. Open the account combobox INSIDE the import card and pick the first
  //    account. Scope to the import card to avoid the navbar profile combobox.
  const card = page.locator("main, [data-slot='card']").filter({ hasText: "Select Account" }).first()
  const trigger = card.getByRole("combobox").first()
  await trigger.click()
  await page.getByRole("option").first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_1c_dropdown_open`)
  // The select options render in a portal at the document root.
  await page.getByRole("option").first().click()
  await shot(page, `preview_${label}_1d_account_picked`)
  await page.getByRole("button", { name: /^continue$/i }).click()

  // 3. Wait for the file upload screen.
  await page.getByText(/drop files here/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_2_upload`)

  // 4. Inject a synthetic CSV file into the hidden input.
  const fileInput = page.locator('input[type="file"]')
  await fileInput.waitFor({ state: "attached" })
  await fileInput.setInputFiles({
    name: "monzo_may.csv",
    mimeType: "text/csv",
    buffer: Buffer.from("date,description,amount\n2026-05-15,TfL,-2.80\n"),
  })
  await shot(page, `preview_${label}_3_filepicked`)

  // 4a. Expand the optional "additional context" disclosure and type a hint.
  //     This is passed to the agent via hints.hint; the textarea only renders
  //     once the disclosure is open.
  await page.getByRole("button", { name: /add additional context/i }).click()
  const contextBox = page.locator("textarea[data-slot='textarea']").first()
  await contextBox.waitFor({ state: "visible", timeout: 5000 })
  await contextBox.fill("Amounts are in EUR; ignore the summary page.")
  await shot(page, `preview_${label}_3a_additional_context`)

  // 5. Trigger the parse → preview flow.
  //    Scope to the import card to avoid the navbar's "Import" button.
  await page.getByRole("main").getByRole("button", { name: /^import$/i }).click()

  // 5a. While parsing, the ReloadingOverlay shows a determinate progress bar plus a
  //     time-driven cosmetic label (parse_progress.ts). Assert the label is one of the
  //     wait phrases as soon as the bar appears (before the short mock parse can finish
  //     and close the overlay), then confirm the bar advances.
  const parseBar = page.locator("[data-slot='progress']").first()
  await parseBar.waitFor({ state: "visible", timeout: 5000 })
  await shot(page, `preview_${label}_3b_parsing_progress`)
  // Scope to the parse overlay (role=dialog) — the cosmetic label words (reading,
  // holdings, categories…) also appear elsewhere on the page, so a page-wide match
  // could pick a hidden element.
  const progressLabel = page
    .getByRole("dialog")
    .getByText(/reading|scanning|pulling|identifying|matching|merchants|categories|holdings|cross-referencing|tidying|amounts|almost there|checking for duplicates|^done$/i)
    .first()
  await progressLabel.waitFor({ state: "visible", timeout: 5000 })
  await page.waitForTimeout(900) // let the mock progress advance past the pre segment
  const valueNow = Number(await parseBar.getAttribute("aria-valuenow"))
  if (!(valueNow > 0)) {
    throw new Error(`Parse progress bar did not advance (aria-valuenow=${valueNow})`)
  }

  await page.getByRole("heading", { name: /^review /i }).waitFor({ timeout: 15000 })
  await page.waitForTimeout(800) // allow tables to render
  await shot(page, `preview_${label}_4_preview`)

  // 5b. Validate that the CostTag is rendered in the review header.
  //     The pill is a `<button>` (TooltipTrigger) carrying a £ / $ / € symbol
  //     and tabular-nums. Match by class + currency-symbol text.
  const costTagInHeader = page
    .locator("button.tabular-nums")
    .filter({ hasText: /[£$€¥]/ })
    .first()
  await costTagInHeader.waitFor({ timeout: 5000 })
  if ((await costTagInHeader.count()) === 0) {
    throw new Error("CostTag not rendered in review header")
  }

  // 5c. Hover the CostTag to expand the breakdown tooltip.
  await costTagInHeader.hover()
  await page.waitForTimeout(400)
  // The tooltip lives in a portal at the document root.
  const tooltipTable = page.locator("[data-slot='tooltip-content'] table").first()
  await tooltipTable.waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_4b_cost_tooltip`)

  // 5d. Confidence is now embedded inline next to the Category select in
  //     unified mode. Confirm at least one row shows the inline % chip when
  //     the agent's pick is intact (we haven't overridden anything yet).
  const inlineConfidence = page
    .locator("td span.tabular-nums")
    .filter({ hasText: /%$/ })
    .first()
  await inlineConfidence.waitFor({ timeout: 5000 })
  if ((await inlineConfidence.count()) === 0) {
    throw new Error("Inline category-confidence indicator missing in unified-mode preview")
  }
  await shot(page, `preview_${label}_4c_inline_confidence`)

  // 6. Submit → confirm dialog.
  await page.getByRole("button", { name: /^submit/i }).click()
  await page.getByText(/confirm import/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_5_confirm`)

  // 7. Confirm → completion screen.
  await page.getByRole("button", { name: /^confirm$/i }).click()
  await page.getByText(/import complete/i).waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_6_complete`)

  // 8. Wizard prep flow — verify the prep step renders with queued + hidden lists.
  await page.goto(`${BASE}/import`, { waitUntil: "domcontentloaded" })
  await page.getByRole("button", { name: /monthly ingestion wizard/i }).click()
  await page.getByRole("heading", { name: /plan this session/i }).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_7_wizard_prep`)

  // 9. Navigate to /import/single (the account-select step renders the
  //    RecentImportsList) and verify the just-completed entry shows a CostTag.
  //    The plain /import URL renders <ImportLanding /> which doesn't show
  //    recents, so we have to go one level deeper.
  await page.goto(`${BASE}/import/single`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /select account/i }).waitFor({ timeout: 10000 })
  await page.waitForTimeout(400)
  await shot(page, `preview_${label}_8a_account_select_with_recents`)
  const recentHeading = page.getByText(/recent imports/i)
  if ((await recentHeading.count()) === 0) {
    throw new Error("Recent-imports section not present on account-select after a completed import")
  }
  const costInRecentList = page
    .locator("ul")
    .locator("button.tabular-nums")
    .filter({ hasText: /[£$€¥]/ })
    .first()
  await costInRecentList.waitFor({ timeout: 5000 })
  if ((await costInRecentList.count()) === 0) {
    throw new Error("CostTag missing on recent-imports list card")
  }
  await shot(page, `preview_${label}_8_recent_imports_with_cost`)

  // 10. Reports → CGT landing → generate → saved-report URL → history list.
  await page.goto(`${BASE}/reports`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^reports$/i }).waitFor({ timeout: 10000 })
  await page.getByRole("button", { name: /^tax\b/i }).waitFor({ timeout: 5000 })
  await page.getByText(/^documents$/i).first().waitFor({ timeout: 5000 })
  await page.getByText(/pick a report to generate/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_9_reports_landing`)

  await page.getByRole("button", { name: /^tax\b/i }).click()
  await page.waitForURL(/\/reports\/tax$/, { timeout: 5000 })
  await page.getByRole("link", { name: /capital gains report/i }).click()
  await page.waitForURL(/\/reports\/cgt$/, { timeout: 5000 })
  await page.getByRole("heading", { name: /capital gains tax report/i }).waitFor({ timeout: 5000 })
  await page.getByText(/^filters$/i).first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_9a_cgt_filter_default`)

  // Generate is gated on a profile. Select one only if none is pre-selected (the
  // page may default to the first profile), then generate.
  const profileTrigger = page.getByRole("combobox").filter({ hasText: /select profile/i }).first()
  if ((await profileTrigger.count()) > 0) {
    await profileTrigger.click()
    await page.getByRole("option").first().click()
  }
  await page.getByRole("button", { name: /^generate$/i }).click()
  await page.waitForURL(/\/reports\/cgt\/[\w-]+$/, { timeout: 10000 })
  await page.getByText(/disposal proceeds/i).waitFor({ timeout: 10000 })
  await page.getByText(/disposal schedule/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_9b_cgt_results`)

  // The Generate PDF button is rendered but we never click it (would trigger
  // a download). Just assert it's present and enabled.
  const pdfButton = page.getByRole("button", { name: /generate pdf|preparing pdf/i })
  await pdfButton.waitFor({ timeout: 5000 })

  // Back to the listing — the just-saved report should appear in Recent reports.
  await page.getByRole("button", { name: /all reports/i }).click()
  await page.waitForURL(/\/reports\/cgt$/, { timeout: 5000 })
  await page.getByText(/recent reports/i).waitFor({ timeout: 5000 })
  await page.getByText(/tax year/i).first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_9c_cgt_history`)

  // 11. Reports → Documents page. Verify the table + pagination footer render
  //     and the mock's orphaned document shows the "Orphaned" badge.
  await page.goto(`${BASE}/reports`, { waitUntil: "domcontentloaded" })
  await page.getByRole("button", { name: /documents/i }).first().click()
  await page.waitForURL(/\/reports\/documents$/, { timeout: 5000 })
  await page.getByRole("heading", { name: /^documents$/i }).waitFor({ timeout: 5000 })
  await page.getByText(/monzo_may_2026\.csv/i).waitFor({ timeout: 5000 })
  const orphanBadge = page.getByText(/^orphaned$/i).first()
  await orphanBadge.waitFor({ timeout: 5000 })
  if ((await orphanBadge.count()) === 0) {
    throw new Error("Orphaned badge missing on the Documents page")
  }
  // Pagination footer (table is now paginated like Transactions).
  await page.getByText(/page \d+ of \d+/i).first().waitFor({ timeout: 5000 })
  await page.getByText(/\d+ documents?/i).first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_10_documents`)

  // 11a. Tax is always in Reports (no opt-in tab, no top-level /tax route).
  //      The Tax page itself: an employment card with its P60 check row, and a
  //      business card, all from the mock's synthetic income.
  await page.goto(`${BASE}/tax?profile=x`, { waitUntil: "domcontentloaded" })
  await page.waitForURL(/\/reports\/tax\?profile=x$/, { timeout: 5000 })
  await page.goto(`${BASE}/reports/tax`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^tax$/i }).waitFor({ timeout: 10000 })
  const employmentCard = page.locator("[data-testid='employment-card']").first()
  await employmentCard.waitFor({ timeout: 15000 })
  await employmentCard.getByText("Employer A").first().waitFor({ timeout: 5000 })
  await employmentCard.locator("[data-testid='check-row']").getByText(/^P60$/).waitFor({ timeout: 15000 })
  const businessCard = page.locator("[data-testid='business-card']").first()
  await businessCard.waitFor({ timeout: 15000 })
  await shot(page, `preview_${label}_10b_tax_page`)

  // 11a1. Earlier-years input on the computation card: saving it adds the "Less:" line.
  const liab = page.locator("[data-slot=card]").filter({ hasText: "Tax computation for" }).first()
  await liab
    .locator("label", { hasText: "Underpaid tax for earlier years included in your tax code" })
    .locator("input")
    .fill("100")
  await liab.getByRole("button", { name: "Save" }).click()
  await liab.getByText("Less: PAYE collected for earlier years through the tax code").first().waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_10b1_earlier_years`)

  // 11a1b. The download button offers both PDFs; nothing is downloaded.
  await page.getByRole("button", { name: /download pdf/i }).click()
  await page.getByRole("menuitem", { name: "Full calculation" }).waitFor({ timeout: 5000 })
  await page.getByRole("menuitem", { name: "Summary" }).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_10b1b_download_menu`)
  await page.keyboard.press("Escape")

  // 11a2. RSU vests: the two seeded vests add up to the payslip line, so
  //       "Link suggested" links both and the row reads Matched.
  const rsuTable = page.getByRole("heading", { name: /^RSU vests$/ }).locator("xpath=..")
  await rsuTable.waitFor({ timeout: 15000 })
  await rsuTable.getByRole("button", { name: /^link suggested$/i }).click()
  await rsuTable.getByText(/2 vest events linked/i).waitFor({ timeout: 10000 })
  await rsuTable.getByText(/^matched$/i).waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_10b2_rsu_linked`)


  // 11b. Tax-document import: landing card -> profile -> upload -> review ->
  //      bank-credit chip remove/re-accept -> save -> summary linking to /reports/tax.
  await page.goto(`${BASE}/import`, { waitUntil: "domcontentloaded" })
  await page.getByRole("button", { name: /import tax documents/i }).click()
  await page.waitForURL(/\/import\/tax$/, { timeout: 5000 })
  const taxMain = page.getByRole("main")
  // The mock has two profiles, so the select is shown; with exactly one it is pre-filled.
  const profileSelect = taxMain.getByRole("combobox", { name: /^profile$/i })
  await profileSelect.waitFor({ timeout: 10000 })
  if ((await taxMain.getByText(/drop files here/i).count()) === 0) {
    await profileSelect.click()
    await page.getByRole("option").first().click()
  }
  await taxMain.getByText(/drop files here/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_11b_tax_upload`)
  await page.locator('input[type="file"]').setInputFiles({
    name: "synthetic_payslips.pdf",
    mimeType: "application/pdf",
    buffer: Buffer.from("%PDF-1.4 synthetic"),
  })
  await taxMain.getByRole("button", { name: /^import$/i }).click()
  await page.getByRole("heading", { name: /review tax documents/i }).waitFor({ timeout: 15000 })
  await page.getByRole("columnheader", { name: /^gross pay$/i }).waitFor({ timeout: 5000 })
  await page.getByTestId("reconciliation-banner").getByText(/P60 pay is .* more than/i).waitFor({ timeout: 5000 })
  await page.getByText(/^P60$/).first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_11c_tax_review`)
  const chip = page.getByTestId("net-pay-chip").first()
  await chip.waitFor({ timeout: 5000 })
  await chip.getByRole("button", { name: /remove bank credit link/i }).click()
  await page.getByRole("button", { name: /link bank credit/i }).first().waitFor({ timeout: 5000 })
  if ((await page.getByTestId("net-pay-chip").count()) !== 0) {
    throw new Error("Removing the bank-credit link left a chip behind")
  }
  await page.getByRole("button", { name: /link bank credit/i }).first().click()
  await page.getByRole("button", { name: /EXAMPLE|Everyday Current/i }).first().click()
  await page.getByTestId("net-pay-chip").first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_11d_tax_relinked`)
  await page.getByRole("button", { name: /^save \d+ records?$/i }).click()
  await page.getByRole("dialog").getByRole("button", { name: /^confirm$/i }).click()
  await page.getByText(/tax records saved/i).waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_11e_tax_done`)
  await page.getByRole("button", { name: /view tax records/i }).click()
  await page.waitForURL(/\/tax\?profile=/, { timeout: 5000 })

  // 12. Budget grid — verify the "Show empty categories" toggle and the
  //     per-period spending-trend tooltip on the Average cell (V0 cleanup).
  await page.goto(`${BASE}/budget?view=overview`, { waitUntil: "domcontentloaded" })
  await page.getByText(/show empty categories/i).waitFor({ timeout: 10000 })
  const emptySwitch = page.locator("[data-slot='switch']").first()
  await emptySwitch.click()
  await shot(page, `preview_${label}_11_budget_toggle`)

  const avgTrigger = page.getByRole("table").locator("[data-slot='tooltip-trigger']").first()
  await avgTrigger.waitFor({ timeout: 5000 })
  await avgTrigger.hover()
  await page.waitForTimeout(300)
  const trendTable = page.locator("[data-slot='tooltip-content'] table").first()
  await trendTable.waitFor({ timeout: 5000 })
  if ((await trendTable.count()) === 0) {
    throw new Error("Budget spending-trend tooltip table did not render on hover")
  }
  await shot(page, `preview_${label}_11b_budget_trend_tooltip`)

  // 12r. Privacy toggle re-renders money in place (no app remount): select a
  //      row on the Transactions view, hide amounts, and confirm the selection
  //      survives while the amount column is masked. Desktop only: the toggle
  //      lives in the mobile menu sheet on small viewports.
  if (view.name === "desktop") {
    await page.goto(`${BASE}/budget?view=table`, { waitUntil: "domcontentloaded" })
    const firstRowCheck = page.getByRole("checkbox", { name: /select transaction/i }).first()
    await firstRowCheck.waitFor({ timeout: 10000 })
    await firstRowCheck.click()
    await page.getByText(/1 selected/i).waitFor({ timeout: 5000 })
    await page.getByRole("button", { name: /hide amounts/i }).click()
    await page.getByText("•").first().waitFor({ timeout: 5000 })
    if (!(await firstRowCheck.isChecked())) {
      throw new Error("Privacy toggle remounted the page: row selection was lost")
    }
    await page.getByText(/1 selected/i).waitFor({ timeout: 5000 })
    await shot(page, `preview_${label}_11c_redacted`)
    await page.getByRole("button", { name: /show amounts/i }).click()
  }

  // 12f. Demand-driven loading + request-keyed cache (issue #52).
  //      Reads the dev-only per-key fetch counter the query cache exposes on
  //      window.__queryFetchCounts. A full page.goto reboots the SPA (fresh
  //      cache); the tab switches below are client-side so the cache persists.
  await page.goto(`${BASE}/portfolio`, { waitUntil: "domcontentloaded" })
  const viewSwitch = page.getByRole("button", { name: /^overview$/i })
  await viewSwitch.waitFor({ timeout: 15000 })
  await page.waitForTimeout(800) // let the Overview fetch start
  const fetchCount = (tag) =>
    page.evaluate((t) => {
      const counts = window.__queryFetchCounts || {}
      return Object.entries(counts)
        .filter(([k]) => k.startsWith(t + "::"))
        .reduce((n, [, v]) => n + v, 0)
    }, tag)

  // Unopened tabs must have issued zero requests for their data. The cache is
  // endpoint-keyed: the Accounts tab's balances query has not fired yet, and
  // Overview's history entry will be shared with the History tab.
  if ((await fetchCount("holdings-balances")) !== 0) {
    throw new Error("Hidden Accounts tab fetched balances eagerly on Overview")
  }
  const summaryFetches = await fetchCount("holdings-summary")
  if (summaryFetches < 1) throw new Error("Overview did not fetch its summary")
  const historyFetches = await fetchCount("holdings-history")
  if (historyFetches < 1) throw new Error("Overview did not fetch history for its delta")

  // Overview -> Accounts -> History -> Overview, client-side.
  await page.getByRole("button", { name: /^accounts$/i }).click()
  await page.waitForTimeout(700)
  await page.getByRole("button", { name: /^history$/i }).click()
  await page.waitForTimeout(700)
  await page.getByRole("button", { name: /^overview$/i }).click()
  await page.waitForTimeout(700)

  const bal = await fetchCount("holdings-balances")
  const histAfter = await fetchCount("holdings-history")
  const summaryAfter = await fetchCount("holdings-summary")
  if (bal !== 1) throw new Error(`Balances fetched ${bal} times across one Accounts open, expected 1`)
  // The History tab reuses Overview's cached entry: zero new fetches.
  if (histAfter !== historyFetches) {
    throw new Error(`History tab refetched shared history (${historyFetches} -> ${histAfter}); cache not shared`)
  }
  // The Accounts view fetches its own as-of-end summary shape (+1); returning
  // to Overview must be a cache hit on top of that.
  if (summaryAfter !== summaryFetches + 1) {
    throw new Error(`Summary fetches ${summaryFetches} -> ${summaryAfter}, expected exactly +1 for the Accounts as-of view`)
  }
  console.log(`[${label}] demand-driven cache OK (summary=${summaryAfter}, balances=${bal}, history=${histAfter})`)

  // 13. Portfolio account drill-down → per-account holdings value-history chart.
  //     Investment account: Allocation/History toggle, then a line chart with a
  //     Total line + per-holding lines and a Monthly/Quarterly/Yearly toggle.
  await page.goto(`${BASE}/portfolio?view=accounts&account=t212-isa-alex`, { waitUntil: "domcontentloaded" })
  const investSheet = page.getByRole("dialog").filter({ hasText: /holdings/i }).first()
  await investSheet.waitFor({ timeout: 15000 })
  // Scope to the sheet: the page header also has a "History" view tab.
  const historyToggle = investSheet.getByRole("button", { name: /^history$/i })
  await historyToggle.waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_12_account_allocation`)
  await historyToggle.click()
  await investSheet.getByRole("button", { name: /^monthly$/i }).waitFor({ timeout: 5000 })
  await investSheet.getByText(/value history/i).waitFor({ timeout: 5000 })
  // The chart legend always carries a Total line.
  await investSheet.getByText(/^Total$/).first().waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_12b_account_history`)
  // Granularity re-buckets without error.
  await investSheet.getByRole("button", { name: /^quarterly$/i }).click()
  await page.waitForTimeout(300)
  await shot(page, `preview_${label}_12c_account_history_quarterly`)

  // 13a. Cash account (no allocation pie): history is shown directly, no toggle.
  await page.goto(`${BASE}/portfolio?view=accounts&account=monzo-current`, { waitUntil: "domcontentloaded" })
  const cashSheet = page.getByRole("dialog").filter({ hasText: /holdings/i }).first()
  await cashSheet.waitFor({ timeout: 15000 })
  await cashSheet.getByText(/value history/i).waitFor({ timeout: 10000 })
  if ((await cashSheet.getByRole("button", { name: /^allocation$/i }).count()) > 0) {
    throw new Error("Allocation toggle should not appear for a cash account with no investment holdings")
  }
  await shot(page, `preview_${label}_12d_cash_account_history`)

  // 14. Investments tab — Overview dashboard (default) then the History ledger.
  await page.goto(`${BASE}/investments`, { waitUntil: "domcontentloaded" })
  // The shared header has no page title; anchor on the Overview/History view
  // toggle and the persistent Accounts filter instead.
  await page.getByRole("button", { name: /^overview$/i }).waitFor({ timeout: 15000 })
  await page.getByRole("button", { name: /^accounts$/i }).waitFor({ timeout: 5000 })
  // Overview is the default view: assert the summary cards + the invested chart.
  await page.getByText(/^cost basis$/i).waitFor({ timeout: 10000 })
  await page.getByText(/cumulative invested/i).waitFor({ timeout: 5000 })
  await shot(page, `preview_${label}_13_investments_overview`)
  // Switch to the History ledger.
  await page.getByRole("button", { name: /^history$/i }).click()
  // The table's Symbol header renders when in-range events exist; otherwise the
  // empty state shows. Accept either so the check is robust to mock-event dates
  // ageing out of the default "last 12 months" window.
  await Promise.race([
    page.getByRole("columnheader", { name: /^symbol$/i }).waitFor({ timeout: 8000 }),
    page.getByText(/no investment events/i).waitFor({ timeout: 8000 }),
  ]).catch(() => {
    throw new Error("Investments History rendered neither the events table nor the empty state")
  })
  await shot(page, `preview_${label}_13b_investments_history`)

  // 15. Pension report — heading, the "free right now" headline rendered as a
  //     money figure (the exact amount moves with the tax year, so assert the
  //     shape, not the number), the year table and both charts, then a forecast
  //     param written to the URL and surviving a cold reload.
  await page.goto(`${BASE}/reports/pension?profile=alex`, { waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^pension report$/i }).waitFor({ timeout: 15000 })
  await page.getByText(/free right now/i).first().waitFor({ timeout: 15000 })
  const headline = page.getByRole("main").locator("p.text-3xl").first()
  await headline.waitFor({ timeout: 15000 })
  const headlineText = await headline.textContent()
  if (!/£\d[\d,]*\.00/.test(headlineText ?? "")) {
    throw new Error(`Free-right-now headline is not a money figure: ${headlineText}`)
  }
  await page.getByText(/annual allowance by tax year/i).first().waitFor({ timeout: 10000 })
  await page.getByText(/^cumulative$/i).first().waitFor({ timeout: 10000 })
  await page.getByText(/forecast in today's money/i).first().waitFor({ timeout: 10000 })
  await page.getByText(/^at retirement$/i).first().waitFor({ timeout: 10000 })
  await shot(page, `preview_${label}_14_pension`)

  // Forecast params live in the URL. Type a decimal money figure key by key:
  // the input's draft must survive the invalid mid-string states ("1234.")
  // and the finished value must land in the URL. Triple-click selects the
  // current value so the typing replaces rather than appends to it.
  const contribInput = page.getByLabel(/monthly contribution/i)
  await contribInput.click({ clickCount: 3 })
  await contribInput.pressSequentially("1234.5", { delay: 40 })
  await page.waitForURL(/contrib=1234\.5/, { timeout: 5000 })
  const contribTyped = await contribInput.inputValue()
  if (contribTyped !== "1234.5") {
    throw new Error(`Key-by-key typing corrupted the contribution input (got "${contribTyped}")`)
  }
  const horizonInput = page.getByLabel(/horizon/i)
  await horizonInput.click({ clickCount: 3 })
  await horizonInput.pressSequentially("60", { delay: 40 })
  await page.waitForURL(/horizon=60/, { timeout: 5000 })
  await page.reload({ waitUntil: "domcontentloaded" })
  await page.getByRole("heading", { name: /^pension report$/i }).waitFor({ timeout: 15000 })
  const horizonAfter = page.getByLabel(/horizon/i)
  await horizonAfter.waitFor({ timeout: 15000 })
  const horizonValue = await horizonAfter.inputValue()
  if (horizonValue !== "60") {
    throw new Error(`Horizon param did not survive reload (got "${horizonValue}")`)
  }
  const contribAfter = await page.getByLabel(/monthly contribution/i).inputValue()
  if (contribAfter !== "1234.5") {
    throw new Error(`Contribution param did not survive reload (got "${contribAfter}")`)
  }
  await shot(page, `preview_${label}_14b_pension_url_state`)

  // 16. View state survives a refresh (plan 31): year, profile, editor dialog, filters, period.
  await checkViewStateSurvivesRefresh(ctx, page, label)

  await ctx.close()
  console.log(`[${label}] OK`)
}

// Verify the `system` theme resolves and live-updates with the OS color scheme,
// specifically on a mobile viewport (the burndown reported this broken on
// mobile). Sets theme=system, flips prefers-color-scheme at runtime, and asserts
// the <html> dark class follows the change listener.
async function checkSystemTheme(browser, viewport, label) {
  const ctx = await browser.newContext({ viewport, colorScheme: "dark" })
  await ctx.addInitScript(() => {
    localStorage.setItem("fynance-api-mode", "mock")
    localStorage.setItem("fynance-theme", "system")
  })
  const page = await ctx.newPage()
  await page.goto(`${BASE}/budget?view=overview`, { waitUntil: "domcontentloaded" })
  await page.waitForFunction(() => document.documentElement.classList.contains("dark"), undefined, { timeout: 6000 })
  await page.emulateMedia({ colorScheme: "light" })
  await page.waitForFunction(() => !document.documentElement.classList.contains("dark"), undefined, { timeout: 6000 })
  await page.emulateMedia({ colorScheme: "dark" })
  await page.waitForFunction(() => document.documentElement.classList.contains("dark"), undefined, { timeout: 6000 })
  await ctx.close()
  console.log(`[system-theme ${label}] OK`)
}

async function main() {
  const browser = await chromium.launch({ headless: true })
  try {
    for (const view of [
      { name: "desktop", viewport: { width: 1440, height: 900 } },
      { name: "mobile", viewport: { width: 390, height: 844 } },
    ]) {
      for (const theme of ["light", "dark"]) {
        await runView(browser, { ...view, theme })
      }
    }
    await checkSystemTheme(browser, { width: 390, height: 844 }, "mobile")
    await checkSystemTheme(browser, { width: 1440, height: 900 }, "desktop")
  } finally {
    await browser.close()
  }
  if (viewStateFailures.length > 0) {
    console.error(`smoke test failed: ${viewStateFailures.length} view-state section(s) failed`)
    for (const failure of viewStateFailures) console.error(failure)
    process.exit(1)
  }
}

main().catch((err) => {
  console.error("smoke test failed:", err)
  process.exit(1)
})
