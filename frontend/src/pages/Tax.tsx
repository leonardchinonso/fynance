import { useEffect, useMemo } from "react"
import { ukTaxYearForDate, ukTaxYearToDates, ukTaxYearsBetween } from "@/api/cgt_filter_params"
import {
  useEarliestDataDate, useIncomeChecks, useIncomeLineTypes, useIncomeRecords, useIncomeSources, useProfilesData, useTaxSummary,
} from "@/hooks/data"
import { useUrlFilters } from "@/hooks/use_url_filters"
import { usePreferredCurrency } from "@/context/preferred_currency_context"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger } from "@/components/ui/select"
import { EmptyState } from "@/components/empty_state"
import { ArrowRight, Plus, Receipt } from "lucide-react"
import { Link } from "react-router-dom"
import { CheckDialog } from "./tax/check_dialog"
import { EmploymentCard } from "./tax/employment_card"
import { ExpenseMappingDialog } from "./tax/expense_mapping_dialog"
import { GiftAidCard, InterestCard } from "./tax/interest_gift_aid_cards"
import { LiabilityCard } from "./tax/liability_card"
import { TaxPackButton } from "./tax/pdf/tax_pack_button"
import { ReadinessChecklist } from "./tax/readiness_checklist"
import { RecordDialog } from "./tax/record_dialog"
import { resolveEditDialog } from "./tax/resolve_edit_dialog"
import { SelfEmploymentCard } from "./tax/self_employment_card"
import { SourceDialog } from "./tax/source_dialog"
import type { EditParam } from "./tax/tax_edit_param"
import { SectionError } from "./tax/tax_ui"
import { useTaxParams } from "./tax/use_tax_params"

/** Year window subtitle; empty for a malformed year coming from the server. */
function yearWindow(taxYear: string): string {
  try {
    const [start, end] = ukTaxYearToDates(taxYear)
    return `${start} to ${end}`
  } catch {
    return ""
  }
}

export function TaxPage() {
  const currentTaxYear = useMemo(() => ukTaxYearForDate(new Date()), [])
  const { taxYear, setTaxYear, edit, editRaw, openEdit, closeEdit } = useTaxParams(currentTaxYear)
  const preferred = usePreferredCurrency()

  const { profileId: activeProfileId, setProfileId } = useUrlFilters()
  const [profilesData, reloadProfiles] = useProfilesData()
  const profilesLoaded = profilesData.status === "succeeded" || profilesData.status === "reloading"
  const profiles = profilesLoaded ? profilesData.value : []
  const activeIsValid = !!activeProfileId && profiles.some((p) => p.id === activeProfileId)
  const profileId = activeIsValid ? activeProfileId : (profiles[0]?.id ?? "")

  const [lineTypes, reloadLineTypes] = useIncomeLineTypes()
  const hasProfile = !!profileId
  const [sourcesData, reloadSources] = useIncomeSources(profileId, hasProfile)
  const [recordsData, reloadRecords] = useIncomeRecords({ profileId, enabled: hasProfile })
  const [checksData, reloadChecks] = useIncomeChecks(profileId, taxYear, hasProfile)
  const [summaryData, reloadSummary] = useTaxSummary(taxYear, profileId, hasProfile)

  const catalogue = lineTypes.status === "succeeded" || lineTypes.status === "reloading" ? lineTypes.value : []
  const allRecords = recordsData.status === "succeeded" || recordsData.status === "reloading" ? recordsData.value : []
  const checks = checksData.status === "succeeded" || checksData.status === "reloading" ? checksData.value : []
  const summary = summaryData.status === "succeeded" || summaryData.status === "reloading" ? summaryData.value : undefined

  const earliestData = useEarliestDataDate(profileId)
  const earliestDate = earliestData.status === "succeeded" || earliestData.status === "reloading" ? earliestData.value : undefined

  const yearOptions = useMemo(() => {
    const years = new Set<string>(ukTaxYearsBetween(earliestDate ?? "9999-01-01", new Date()))
    for (const r of allRecords) years.add(r.tax_year)
    const earliestRecordYear = [...years].sort()[0]
    return ukTaxYearsBetween(`${earliestRecordYear.slice(0, 4)}-12-31`, new Date())
      .concat([...years].filter((y) => y > currentTaxYear))
      .sort((a, b) => b.localeCompare(a))
  }, [allRecords, earliestDate, currentTaxYear])

  function reloadAll() {
    reloadSources()
    reloadRecords()
    reloadChecks()
    reloadSummary()
  }

  function saved() {
    closeEdit()
    reloadAll()
  }

  const windowLabel = yearWindow(taxYear)
  const yearRecords = (sourceId: string) =>
    allRecords.filter((r) => r.source_id === sourceId && r.tax_year === taxYear)
  const checkOf = (sourceId: string) => checks.find((c) => c.source_id === sourceId)

  const sources = sourcesData.status === "succeeded" || sourcesData.status === "reloading" ? sourcesData.value : []
  const employmentSources = sources.filter((s) => s.source_type === "employment")
  const businessSources = sources.filter((s) => s.source_type === "self_employment")

  const resolution = resolveEditDialog(edit, {
    profileId, profilesLoaded,
    taxYear, sources: sourcesData, records: recordsData, checks: checksData, lineTypes, summary: summaryData,
  })
  const dialog = resolution.state === "open" ? resolution.dialog : null
  const openEditor = (next: EditParam) => openEdit(next, profiles.length > 1 ? profileId : undefined)
  const dropEdit = resolution.state === "missing" || (editRaw !== "" && edit === null)
  useEffect(() => {
    if (dropEdit) closeEdit()
  }, [dropEdit, closeEdit])

  if (profilesData.status === "failed" || (profilesLoaded && profiles.length === 0)) {
    return (
      <div className="space-y-4">
        <h1 className="text-lg font-semibold">Tax</h1>
        {profilesData.status === "failed" ? (
          <SectionError error={profilesData.error} onRetry={reloadProfiles} />
        ) : (
          <EmptyState title="No profiles yet" message="Create a profile in Settings, then record its income here." />
        )}
      </div>
    )
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="text-lg font-semibold">Tax</h1>
        {profiles.length > 1 && (
          <Select value={profileId} onValueChange={(v) => v && setProfileId(v)}>
            <SelectTrigger className="w-[160px]" aria-label="Taxpayer profile">
              <span>{profiles.find((p) => p.id === profileId)?.name ?? "Profile"}</span>
            </SelectTrigger>
            <SelectContent>
              {profiles.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}
            </SelectContent>
          </Select>
        )}
        <Select value={taxYear} onValueChange={(v) => v && setTaxYear(v)}>
          <SelectTrigger className="w-[150px]">
            <span>{taxYear}</span>
          </SelectTrigger>
          <SelectContent>
            {yearOptions.map((y) => (
              <SelectItem key={y} value={y}>{y === currentTaxYear ? `${y} (current)` : y}</SelectItem>
            ))}
          </SelectContent>
        </Select>
        {windowLabel && <span className="text-sm text-muted-foreground">{windowLabel}</span>}
        <div className="flex-1" />
        <TaxPackButton profileId={profileId} taxYear={taxYear} />
        <Button size="sm" onClick={() => openEditor({ kind: "source", sourceId: null })} disabled={!profileId}>
          <Plus className="mr-1.5 h-4 w-4" />
          Add income source
        </Button>
      </div>

      <Link
        to="/reports/cgt"
        className="group flex items-center gap-3 rounded-xl border bg-card p-4 transition-all hover:border-foreground/30 hover:shadow-sm"
      >
        <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-secondary text-secondary-foreground">
          <Receipt className="h-5 w-5" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="text-sm font-semibold">Capital gains report</div>
          <p className="text-xs text-muted-foreground">Disposals, gains and S104 pool workings for any tax year.</p>
        </div>
        <ArrowRight className="h-4 w-4 shrink-0 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
      </Link>

      <ReadinessChecklist data={summaryData} taxYear={taxYear} onRetry={reloadSummary} />
      <LiabilityCard taxYear={taxYear} profileId={profileId} />

      {sourcesData.status === "failed" && <SectionError error={sourcesData.error} onRetry={reloadSources} />}
      {lineTypes.status === "failed" && <SectionError error={lineTypes.error} onRetry={reloadLineTypes} />}

      {sourcesData.status === "succeeded" && sources.length === 0 && (
        <EmptyState
          title="No income sources yet"
          message="Add an employer or a business for this taxpayer, then record payslips and sales against it."
          action={{ label: "Add income source", onClick: () => openEditor({ kind: "source", sourceId: null }) }}
        />
      )}

      {employmentSources.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-sm font-semibold text-muted-foreground">Employment</h2>
          {employmentSources.map((s) => (
            <EmploymentCard
              key={s.id}
              source={s}
              summary={summary?.employment.find((e) => e.source_id === s.id)}
              records={yearRecords(s.id)}
              check={checkOf(s.id)}
              catalogue={catalogue}
              taxYear={taxYear}
              currency={preferred}
              onEditSource={() => openEditor({ kind: "source", sourceId: s.id })}
              onAddRecord={() => openEditor({ kind: "record", sourceId: s.id, recordId: null })}
              onEditRecord={(record) => openEditor({ kind: "record", sourceId: s.id, recordId: record.id })}
              onEditCheck={() => openEditor({ kind: "check", sourceId: s.id })}
              reload={reloadAll}
            />
          ))}
        </section>
      )}

      {businessSources.length > 0 && (
        <section className="space-y-3">
          <h2 className="text-sm font-semibold text-muted-foreground">Self-employment</h2>
          {businessSources.map((s) => (
            <SelfEmploymentCard
              key={s.id}
              source={s}
              summary={summary?.self_employment.find((e) => e.source_id === s.id)}
              records={yearRecords(s.id)}
              check={checkOf(s.id)}
              catalogue={catalogue}
              taxYear={taxYear}
              currency={preferred}
              onEditSource={() => openEditor({ kind: "source", sourceId: s.id })}
              onAddRecord={() => openEditor({ kind: "record", sourceId: s.id, recordId: null })}
              onEditRecord={(record) => openEditor({ kind: "record", sourceId: s.id, recordId: record.id })}
              onEditCheck={() => openEditor({ kind: "check", sourceId: s.id })}
              onMapCategories={() => openEditor({ kind: "mapping", sourceId: s.id })}
              reload={reloadAll}
            />
          ))}
        </section>
      )}

      <div className="grid gap-4 lg:grid-cols-2">
        <InterestCard data={summaryData} taxYear={taxYear} onRetry={reloadSummary} />
        <GiftAidCard data={summaryData} taxYear={taxYear} onRetry={reloadSummary} />
      </div>

      {dialog?.kind === "source" && (
        <SourceDialog profileId={profileId} source={dialog.source} onClose={closeEdit} onSaved={saved} />
      )}
      {dialog?.kind === "record" && (
        <RecordDialog
          source={dialog.source}
          record={dialog.record}
          taxYear={taxYear}
          catalogue={catalogue}
          onClose={closeEdit}
          onSaved={saved}
        />
      )}
      {dialog?.kind === "check" && (
        <CheckDialog
          source={dialog.source}
          check={dialog.check}
          taxYear={taxYear}
          onClose={closeEdit}
          onSaved={saved}
        />
      )}
      {dialog?.kind === "mapping" && (
        <ExpenseMappingDialog
          source={dialog.source}
          unmapped={summary?.self_employment.find((e) => e.source_id === dialog.source.id)?.bank_expenses.unmapped ?? []}
          catalogue={catalogue}
          currency={preferred}
          onClose={closeEdit}
          onSaved={saved}
        />
      )}
    </div>
  )
}
