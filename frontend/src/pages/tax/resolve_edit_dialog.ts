import type { IncomeCheck } from "@/bindings/IncomeCheck"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { IncomeSource } from "@/bindings/IncomeSource"
import type { LineTypeInfo } from "@/bindings/LineTypeInfo"
import type { TaxYearSummary } from "@/bindings/TaxYearSummary"
import type { RemoteData } from "@/lib/remote_data"
import type { EditParam } from "./tax_edit_param"

export type DialogState =
  | { kind: "source"; source: IncomeSource | null }
  | { kind: "record"; source: IncomeSource; record: IncomeRecord | null }
  | { kind: "check"; source: IncomeSource; check: IncomeCheck | undefined }
  | { kind: "mapping"; source: IncomeSource }

/**
 * `pending`: the data the dialog needs is still loading, keep the param.
 * `missing`: the data has loaded and what the param names is not there, drop it.
 */
export type EditResolution =
  | { state: "none" | "pending" | "missing" }
  | { state: "open"; dialog: DialogState }

export interface EditContext {
  profileId: string
  profilesLoaded: boolean
  taxYear: string
  sources: RemoteData<IncomeSource[]>
  records: RemoteData<IncomeRecord[]>
  checks: RemoteData<IncomeCheck[]>
  lineTypes: RemoteData<LineTypeInfo[]>
  summary: RemoteData<TaxYearSummary>
}

const PENDING: EditResolution = { state: "pending" }
const MISSING: EditResolution = { state: "missing" }

function valueOf<T>(data: RemoteData<T>): T | undefined {
  return data.status === "succeeded" || data.status === "reloading" ? data.value : undefined
}

/** A failed query is settled: the dialog opens as it does today, with that data empty. */
function settled(data: RemoteData<unknown>): boolean {
  return data.status !== "idle" && data.status !== "loading"
}

/**
 * Turn the `?edit=` param into the dialog to render. Sources, records and
 * checks are fetched per profile and the records and checks per tax year, so
 * a dialog whose source or record belongs to another profile or year is
 * `missing`.
 */
export function resolveEditDialog(edit: EditParam | null, ctx: EditContext): EditResolution {
  if (!edit) return { state: "none" }
  if (ctx.profileId === "") return ctx.profilesLoaded ? MISSING : PENDING
  if (edit.kind === "source" && edit.sourceId === null) {
    return { state: "open", dialog: { kind: "source", source: null } }
  }

  const sources = valueOf(ctx.sources)
  if (!sources) return PENDING
  const source = sources.find((s) => s.id === edit.sourceId)
  if (!source) return MISSING

  switch (edit.kind) {
    case "source":
      return { state: "open", dialog: { kind: "source", source } }
    case "record": {
      if (!settled(ctx.lineTypes)) return PENDING
      if (edit.recordId === null) return { state: "open", dialog: { kind: "record", source, record: null } }
      const records = valueOf(ctx.records)
      if (!records) return PENDING
      const record = records.find(
        (r) => r.id === edit.recordId && r.source_id === source.id && r.tax_year === ctx.taxYear,
      )
      return record ? { state: "open", dialog: { kind: "record", source, record } } : MISSING
    }
    case "check": {
      const checks = valueOf(ctx.checks)
      if (!checks) return PENDING
      const check = checks.find((c) => c.source_id === source.id)
      return { state: "open", dialog: { kind: "check", source, check } }
    }
    case "mapping":
      if (source.source_type !== "self_employment") return MISSING
      if (!settled(ctx.lineTypes) || !settled(ctx.summary)) return PENDING
      return { state: "open", dialog: { kind: "mapping", source } }
  }
}
