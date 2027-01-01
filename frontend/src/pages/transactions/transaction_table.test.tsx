// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest"
import { afterEach, describe, it, expect, vi } from "vitest"
import { cleanup, fireEvent, render, screen } from "@testing-library/react"
import type { Transaction } from "@/types"
import { TransactionTable } from "./transaction_table"

const patchTransaction = vi.fn()

vi.mock("@/api/client", () => ({ api: { patchTransaction: (...args: unknown[]) => patchTransaction(...args) } }))
vi.mock("@/hooks/data", () => ({ useDocuments: () => [{ status: "not_loaded" }] }))
vi.mock("@/context/category_names_context", () => ({ useResolveCategoryName: () => (id: string) => id }))
vi.mock("@/context/preferred_currency_context", () => ({
  usePreferredCurrency: () => "GBP",
  useCurrenciesFromContext: () => [],
}))

/** Invented figures and names (repo is public). */
const row: Transaction = {
  id: "t1",
  date: "2026-01-02",
  description: "SHOP",
  normalized: "Shop",
  amount: "-10.00",
  currency: "GBP",
  account_id: "a1",
  category_id: null,
  category_source: null,
  confidence: null,
  notes: null,
  is_recurring: false,
  exclude_from_summary: false,
  fingerprint: "f1",
  fitid: null,
  source_document_ids: [],
}

function renderTable(transaction: Transaction) {
  render(
    <TransactionTable
      data={{ status: "succeeded", value: { result: { data: [transaction], total: 1 } } } as never}
      page={1}
      pageSize={10}
      onPageChange={() => {}}
      onPageSizeChange={() => {}}
      accountNames={{}}
      sortDir="desc"
      onSort={() => {}}
      selectedIds={new Set()}
      onSelectedChange={() => {}}
      onRequestDelete={() => {}}
    />,
  )
}

afterEach(() => {
  cleanup()
  patchTransaction.mockReset()
})

describe("transaction notes", () => {
  it("saves a new note and shows it on the row", async () => {
    patchTransaction.mockResolvedValue({ ...row, notes: "Birthday present" })
    renderTable(row)
    fireEvent.click(screen.getByRole("button", { name: "Add note" }))
    fireEvent.change(await screen.findByRole("textbox", { name: "Note" }), {
      target: { value: "  Birthday present " },
    })
    fireEvent.click(screen.getByRole("button", { name: "Save" }))
    expect(await screen.findByText("Birthday present", { selector: "p" })).toBeInTheDocument()
    expect(patchTransaction).toHaveBeenCalledWith("t1", { notes: "Birthday present" })
  })

  it("clears a note when saved blank", async () => {
    patchTransaction.mockResolvedValue({ ...row, notes: "" })
    renderTable({ ...row, notes: "Old note" })
    fireEvent.click(screen.getByRole("button", { name: "Edit note" }))
    fireEvent.change(await screen.findByRole("textbox", { name: "Note" }), { target: { value: "  " } })
    fireEvent.click(screen.getByRole("button", { name: "Save" }))
    expect(await screen.findByRole("button", { name: "Add note" })).toBeInTheDocument()
    expect(screen.queryByText("Old note", { selector: "p" })).not.toBeInTheDocument()
    expect(patchTransaction).toHaveBeenCalledWith("t1", { notes: "" })
  })

  it("keeps the editor open when the save fails", async () => {
    patchTransaction.mockRejectedValue(new Error("nope"))
    renderTable({ ...row, notes: "Old note" })
    fireEvent.click(screen.getByRole("button", { name: "Edit note" }))
    fireEvent.click(await screen.findByRole("button", { name: "Save" }))
    expect(await screen.findByText("Could not save the note.")).toBeInTheDocument()
    expect(screen.getByRole("textbox", { name: "Note" })).toHaveValue("Old note")
  })
})
