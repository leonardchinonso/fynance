import { api } from "@/api/client"
import type { PensionReport } from "@/bindings/PensionReport"
import type { TaxConfigEntry } from "@/bindings/TaxConfigEntry"
import { useQuery } from "@/hooks/use_query"
import type { RemoteData } from "@/lib/remote_data"

/**
 * The whole pension report for one profile. The profile is a hard input:
 * switching shows a fresh loading state rather than the previous profile's
 * allowance figures.
 */
export function usePensionReport(profileId: string): [RemoteData<PensionReport>, () => void] {
  return useQuery(() => api.getPensionReport(profileId), {
    tag: "pension-report", hard: [profileId], soft: [], enabled: !!profileId,
  })
}

/**
 * Statutory tax parameters for one year. Lives here rather than in
 * use_tax.ts so the pension feature stays self-contained in its own files
 * (plan 33 D13); the forecast reads the `kind = 'income'` keys out of it.
 */
export function useTaxConfig(taxYear: string): [RemoteData<TaxConfigEntry[]>, () => void] {
  return useQuery(() => api.getTaxConfig(taxYear), {
    tag: "tax-config", hard: [taxYear], soft: [],
  })
}