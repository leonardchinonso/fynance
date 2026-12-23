import { describe, expect, it } from "vitest"
import type { IncomeCheck } from "@/bindings/IncomeCheck"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { IncomeSource } from "@/bindings/IncomeSource"
import type { LineTypeInfo } from "@/bindings/LineTypeInfo"
import type { TaxYearSummary } from "@/bindings/TaxYearSummary"
import { RemoteData } from "@/lib/remote_data"
import { resolveEditDialog } from "./resolve_edit_dialog"
import type { EditContext } from "./resolve_edit_dialog"

const employer = { id: "s1", profile_id: "p1", source_type: "employment", name: "Fake Employer Ltd" } as IncomeSource
const business = { id: "s2", profile_id: "p1", source_type: "self_employment", name: "Fake Trading" } as IncomeSource
const payslip = { id: "r1", source_id: "s1", tax_year: "2025-26" } as IncomeRecord
const oldPayslip = { id: "r0", source_id: "s1", tax_year: "2024-25" } as IncomeRecord
const p60 = { id: "c1", source_id: "s1", tax_year: "2025-26" } as IncomeCheck

function ctx(over: Partial<EditContext> = {}): EditContext {
  return {
    profileId: "p1",
    profilesLoaded: true,
    taxYear: "2025-26",
    sources: RemoteData.succeeded([employer, business]),
    records: RemoteData.succeeded([payslip, oldPayslip]),
    checks: RemoteData.succeeded([p60]),
    lineTypes: RemoteData.succeeded([] as LineTypeInfo[]),
    summary: RemoteData.succeeded({} as TaxYearSummary),
    ...over,
  }
}

const loading = <T,>() => RemoteData.loading<T>()

describe("resolveEditDialog", () => {
  it("is none without a param", () => {
    expect(resolveEditDialog(null, ctx())).toEqual({ state: "none" })
  })

  it("opens the add-source form once a profile is known, without waiting for sources", () => {
    const edit = { kind: "source", sourceId: null } as const
    expect(resolveEditDialog(edit, ctx({ sources: loading() }))).toEqual({
      state: "open", dialog: { kind: "source", source: null },
    })
    expect(resolveEditDialog(edit, ctx({ profileId: "", profilesLoaded: false })).state).toBe("pending")
  })

  it("drops the param when there is no profile to edit for", () => {
    const edit = { kind: "source", sourceId: null } as const
    expect(resolveEditDialog(edit, ctx({ profileId: "", profilesLoaded: true })).state).toBe("missing")
  })

  it("opens an existing source, and keeps the param while sources load", () => {
    const edit = { kind: "source", sourceId: "s1" } as const
    expect(resolveEditDialog(edit, ctx())).toEqual({ state: "open", dialog: { kind: "source", source: employer } })
    expect(resolveEditDialog(edit, ctx({ sources: loading() })).state).toBe("pending")
    expect(resolveEditDialog(edit, ctx({ sources: RemoteData.failed("boom") })).state).toBe("pending")
  })

  it("treats a source from another profile as missing once sources have loaded", () => {
    const edit = { kind: "source", sourceId: "other-profile-source" } as const
    expect(resolveEditDialog(edit, ctx()).state).toBe("missing")
    expect(resolveEditDialog(edit, ctx({ sources: loading() })).state).toBe("pending")
  })

  it("opens an existing record of the page's year", () => {
    const edit = { kind: "record", sourceId: "s1", recordId: "r1" } as const
    expect(resolveEditDialog(edit, ctx())).toEqual({
      state: "open", dialog: { kind: "record", source: employer, record: payslip },
    })
    expect(resolveEditDialog(edit, ctx({ records: loading() })).state).toBe("pending")
  })

  it("treats an unknown record, another source's record or another year's record as missing", () => {
    expect(resolveEditDialog({ kind: "record", sourceId: "s1", recordId: "nope" }, ctx()).state).toBe("missing")
    expect(resolveEditDialog({ kind: "record", sourceId: "s2", recordId: "r1" }, ctx()).state).toBe("missing")
    expect(resolveEditDialog({ kind: "record", sourceId: "s1", recordId: "r0" }, ctx()).state).toBe("missing")
  })

  it("opens a new record for a known source, and drops it for an unknown one", () => {
    expect(resolveEditDialog({ kind: "record", sourceId: "s1", recordId: null }, ctx())).toEqual({
      state: "open", dialog: { kind: "record", source: employer, record: null },
    })
    expect(resolveEditDialog({ kind: "record", sourceId: "zzz", recordId: null }, ctx()).state).toBe("missing")
  })

  it("waits for the line-type catalogue before a record or mapping editor, but not when it failed", () => {
    const record = { kind: "record", sourceId: "s1", recordId: null } as const
    expect(resolveEditDialog(record, ctx({ lineTypes: loading() })).state).toBe("pending")
    expect(resolveEditDialog(record, ctx({ lineTypes: RemoteData.failed("boom") })).state).toBe("open")
  })

  it("opens the check dialog on the year's existing check, or on none to create one", () => {
    const edit = { kind: "check", sourceId: "s1" } as const
    expect(resolveEditDialog(edit, ctx())).toEqual({
      state: "open", dialog: { kind: "check", source: employer, check: p60 },
    })
    expect(resolveEditDialog(edit, ctx({ checks: RemoteData.succeeded([]) }))).toEqual({
      state: "open", dialog: { kind: "check", source: employer, check: undefined },
    })
    expect(resolveEditDialog(edit, ctx({ checks: loading() })).state).toBe("pending")
  })

  it("opens the expense mapping only for a business source, once the summary has settled", () => {
    expect(resolveEditDialog({ kind: "mapping", sourceId: "s2" }, ctx())).toEqual({
      state: "open", dialog: { kind: "mapping", source: business },
    })
    expect(resolveEditDialog({ kind: "mapping", sourceId: "s1" }, ctx()).state).toBe("missing")
    expect(resolveEditDialog({ kind: "mapping", sourceId: "s2" }, ctx({ summary: loading() })).state).toBe("pending")
    expect(resolveEditDialog({ kind: "mapping", sourceId: "s2" }, ctx({ summary: RemoteData.failed("boom") })).state).toBe("open")
  })
})
