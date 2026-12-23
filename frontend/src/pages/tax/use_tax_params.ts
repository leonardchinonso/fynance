import { useCallback, useMemo } from "react"
import { useUrlState } from "@/hooks/use_url_state"
import { parseEditParam, serializeEditParam } from "./tax_edit_param"
import type { EditParam } from "./tax_edit_param"
import { resolveTaxYear, serializeTaxYear } from "./tax_params"

/**
 * The Tax page's `?year=` and `?edit=` params. Profile is `?profile=`, owned
 * by `useUrlFilters`. Opening an editor pushes history so Back closes it, and
 * can carry the resolved profile in the same write so the link stands alone;
 * closing replaces the entry. Never write these in the same handler tick as a
 * `useUrlFilters` write: the router does not queue functional updaters.
 */
export function useTaxParams(currentTaxYear: string) {
  const { get, set } = useUrlState()

  const taxYear = resolveTaxYear(get("year"), currentTaxYear)
  const editRaw = get("edit")
  const edit = useMemo(() => parseEditParam(editRaw), [editRaw])

  const setTaxYear = useCallback(
    (year: string) => set({ year: serializeTaxYear(year, currentTaxYear) }, { push: true }),
    [set, currentTaxYear]
  )
  const openEdit = useCallback(
    (next: EditParam, profile?: string) =>
      set({ edit: serializeEditParam(next), ...(profile ? { profile } : {}) }, { push: true }),
    [set]
  )
  const closeEdit = useCallback(() => set({ edit: null }), [set])

  return { taxYear, setTaxYear, edit, editRaw, openEdit, closeEdit }
}
