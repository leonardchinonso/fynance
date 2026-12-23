// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import type { ReactNode } from "react"
import { act, cleanup, renderHook } from "@testing-library/react"
import { MemoryRouter, useLocation, useNavigate } from "react-router-dom"
import { useUrlFilters } from "@/hooks/use_url_filters"
import { useTaxParams } from "./use_tax_params"

const CURRENT = "2025-26"

function setup(initialEntry: string) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <MemoryRouter initialEntries={[initialEntry]}>{children}</MemoryRouter>
  )
  return renderHook(
    () => ({
      tax: useTaxParams(CURRENT),
      filters: useUrlFilters(),
      location: useLocation(),
      navigate: useNavigate(),
    }),
    { wrapper }
  )
}

beforeEach(() => localStorage.clear())
afterEach(cleanup)

describe("useTaxParams", () => {
  it("defaults to the current year with a clean URL", () => {
    const { result } = setup("/reports/tax")
    expect(result.current.tax.taxYear).toBe(CURRENT)
    expect(result.current.location.search).toBe("")
  })

  it("reads a deep-linked year and ignores a malformed one", () => {
    expect(setup("/reports/tax?year=2024-25").result.current.tax.taxYear).toBe("2024-25")
    expect(setup("/reports/tax?year=nonsense").result.current.tax.taxYear).toBe(CURRENT)
  })

  it("writes the year, and drops the param again for the current year", () => {
    const { result } = setup("/reports/tax")
    act(() => result.current.tax.setTaxYear("2024-25"))
    expect(result.current.location.search).toBe("?year=2024-25")
    act(() => result.current.tax.setTaxYear(CURRENT))
    expect(result.current.location.search).toBe("")
  })

  it("pushes history so Back returns to the previous year", () => {
    const { result } = setup("/reports/tax")
    act(() => result.current.tax.setTaxYear("2024-25"))
    act(() => result.current.navigate(-1))
    expect(result.current.location.search).toBe("")
    expect(result.current.tax.taxYear).toBe(CURRENT)
  })

  it("keeps the profile when the year changes, and the year when the profile changes", () => {
    const { result } = setup("/reports/tax?profile=p1")
    act(() => result.current.tax.setTaxYear("2024-25"))
    expect(new URLSearchParams(result.current.location.search).get("profile")).toBe("p1")
    expect(result.current.tax.taxYear).toBe("2024-25")

    act(() => result.current.filters.setProfileId("p2"))
    const params = new URLSearchParams(result.current.location.search)
    expect(params.get("profile")).toBe("p2")
    expect(params.get("year")).toBe("2024-25")
    expect(localStorage.getItem("fynance-profile")).toBe("p2")
  })

  it("reads a deep-linked editor and ignores a malformed one", () => {
    expect(setup("/reports/tax?edit=record/s1/r1").result.current.tax.edit).toEqual({
      kind: "record", sourceId: "s1", recordId: "r1",
    })
    expect(setup("/reports/tax?edit=nonsense").result.current.tax.edit).toBeNull()
  })

  it("opens an editor with a new history entry, so Back closes it", () => {
    const { result } = setup("/reports/tax?year=2024-25&profile=p1")
    act(() => result.current.tax.openEdit({ kind: "source", sourceId: null }))
    const params = new URLSearchParams(result.current.location.search)
    expect(params.get("edit")).toBe("source/new")
    expect(params.get("year")).toBe("2024-25")
    expect(params.get("profile")).toBe("p1")

    act(() => result.current.navigate(-1))
    expect(new URLSearchParams(result.current.location.search).get("edit")).toBeNull()
    expect(result.current.tax.edit).toBeNull()
  })

  it("writes the profile in the same entry as the editor when given one", () => {
    const { result } = setup("/reports/tax?year=2024-25")
    act(() => result.current.tax.openEdit({ kind: "check", sourceId: "s1" }, "p2"))
    const params = new URLSearchParams(result.current.location.search)
    expect(params.get("edit")).toBe("check/s1")
    expect(params.get("profile")).toBe("p2")
    expect(params.get("year")).toBe("2024-25")

    act(() => result.current.navigate(-1))
    expect(result.current.location.search).toBe("?year=2024-25")
  })

  it("closing removes the param in place and keeps year and profile", () => {
    const { result } = setup("/reports/tax?year=2024-25&profile=p1&edit=check/s1")
    act(() => result.current.tax.closeEdit())
    expect(result.current.location.search).toBe("?year=2024-25&profile=p1")
    expect(result.current.tax.edit).toBeNull()
  })
})
