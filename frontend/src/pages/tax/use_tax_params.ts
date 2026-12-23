import { useCallback } from "react"
import { useUrlState } from "@/hooks/use_url_state"
import { resolveTaxYear, serializeTaxYear } from "./tax_params"

/** The Tax page's `?year=` param. Profile is `?profile=`, owned by `useUrlFilters`. */
export function useTaxParams(currentTaxYear: string) {
  const { get, set } = useUrlState()

  const taxYear = resolveTaxYear(get("year"), currentTaxYear)

  const setTaxYear = useCallback(
    (year: string) => set({ year: serializeTaxYear(year, currentTaxYear) }, { push: true }),
    [set, currentTaxYear]
  )

  return { taxYear, setTaxYear }
}
