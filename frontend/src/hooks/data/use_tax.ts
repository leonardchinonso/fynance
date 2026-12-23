import { api } from "@/api/client"
import type { IncomeCheck } from "@/bindings/IncomeCheck"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { IncomeSource } from "@/bindings/IncomeSource"
import type { LineTypeInfo } from "@/bindings/LineTypeInfo"
import type { TaxInputs } from "@/bindings/TaxInputs"
import type { TaxLiability } from "@/bindings/TaxLiability"
import type { TaxYearSummary } from "@/bindings/TaxYearSummary"
import type { VestCandidate } from "@/bindings/VestCandidate"
import type { RemoteData } from "@/lib/remote_data"
import { combineRemoteData } from "@/lib/remote_data"
import { useQuery } from "@/hooks/use_query"
import { useInvestments } from "./use_investments"

/** The line-type catalogue the tables build their columns from. Session-stable. */
export function useIncomeLineTypes(): [RemoteData<LineTypeInfo[]>, () => void] {
  return useQuery(() => api.listIncomeLineTypes(), {
    tag: "income-line-types", hard: [], soft: [], static: true,
  })
}

export function useIncomeSources(profileId: string, enabled = true): [RemoteData<IncomeSource[]>, () => void] {
  return useQuery(() => api.listIncomeSources(profileId), {
    tag: "income-sources", hard: [profileId], soft: [], enabled,
  })
}

/**
 * Income records. With no `profileId` this lists every profile's records.
 * The Tax page filters by year client-side to derive its year picker.
 */
export function useIncomeRecords(
  { profileId, enabled = true }: { profileId?: string; enabled?: boolean } = {},
): [RemoteData<IncomeRecord[]>, () => void] {
  return useQuery(() => api.listIncomeRecords({ profileId }), {
    tag: "income-records", hard: [profileId], soft: [], enabled,
  })
}

export function useIncomeChecks(
  profileId: string, taxYear: string, enabled = true,
): [RemoteData<IncomeCheck[]>, () => void] {
  return useQuery(() => api.listIncomeChecks({ profileId, taxYear }), {
    tag: "income-checks", hard: [profileId, taxYear], soft: [], enabled,
  })
}

/** One profile's tax-year summary. Both inputs are hard: switching shows a fresh loading state. */
export function useTaxSummary(
  taxYear: string, profileId: string, enabled = true,
): [RemoteData<TaxYearSummary>, () => void] {
  return useQuery(() => api.getTaxSummary(taxYear, profileId), {
    tag: "tax-summary", hard: [taxYear, profileId], soft: [], enabled,
  })
}

/** One profile's self-assessment computation. Both inputs are hard, as for `useTaxSummary`. */
export function useTaxLiability(
  taxYear: string, profileId: string, enabled = true,
): [RemoteData<TaxLiability>, () => void] {
  return useQuery(() => api.getTaxLiability(taxYear, profileId), {
    tag: "tax-liability", hard: [taxYear, profileId], soft: [], enabled,
  })
}

/** The taxpayer's own figures for the year (tax withheld at source, payments on account). */
export function useTaxInputs(
  profileId: string, taxYear: string, enabled = true,
): [RemoteData<TaxInputs>, () => void] {
  return useQuery(() => api.getTaxInputs(profileId, taxYear), {
    tag: "tax-inputs", hard: [profileId, taxYear], soft: [], enabled,
  })
}

/** `vest` events near a record's RSU line. */
export function useVestCandidates(recordId: string): [RemoteData<VestCandidate[]>, () => void] {
  return useQuery(() => api.listVestCandidates(recordId), {
    tag: "vest-candidates", hard: [recordId], soft: [],
  })
}

/**
 * Earliest date (YYYY-MM-DD) across the profile's transactions and the
 * investment ledger, or undefined when there is neither. The Tax year picker
 * reaches back this far.
 */
export function useEarliestDataDate(profileId: string): RemoteData<string | undefined> {
  const [txns] = useQuery(
    () => api.getTransactions({ page: 1, limit: 1, sort: "date", sort_dir: "asc", profile_id: profileId || undefined }),
    { tag: "earliest-transaction", hard: [profileId], soft: [], enabled: !!profileId },
  )
  const [events] = useInvestments()
  return combineRemoteData([txns, events] as const, ([page, ledger]) => {
    const dates = [page.data[0]?.date, ...ledger.map((e) => e.date)].filter((d): d is string => !!d)
    return dates.length ? dates.map((d) => d.slice(0, 10)).sort()[0] : undefined
  })
}
