import { useState } from "react"
import { api } from "@/api/client"
import { usePreferredCurrency } from "@/context/preferred_currency_context"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { ChevronDown, Download } from "lucide-react"
import { errorMessage } from "../tax_ui"
import { buildTaxPack } from "./tax_pack_data"
import { buildTaxSummary } from "./tax_summary_data"

type PackKind = "full" | "summary"

async function fullPackPdf(profileId: string, taxYear: string, currency: string): Promise<Blob> {
  let liabilityError: string | null = null
  const [summary, sources, records, catalogue, profiles, cgt, liability] = await Promise.all([
    api.getTaxSummary(taxYear, profileId),
    api.listIncomeSources(profileId),
    api.listIncomeRecords({ profileId, taxYear }),
    api.listIncomeLineTypes(),
    api.getProfiles(),
    api.getCapitalGains({ profileId, period: { kind: "tax-year", taxYear } }).catch(() => null),
    api.getTaxLiability(taxYear, profileId).catch((err: unknown) => {
      liabilityError = errorMessage(err)
      return null
    }),
  ])
  const pack = buildTaxPack({
    profileName: profiles.find((p) => p.id === profileId)?.name ?? profileId,
    summary, sources, records, catalogue, cgt, liability, liabilityError, currency,
    generatedAt: new Date(),
  })
  const [{ pdf }, { TaxPackDocument }] = await Promise.all([
    import("@react-pdf/renderer"),
    import("./tax_pack_document"),
  ])
  return pdf(<TaxPackDocument pack={pack} />).toBlob()
}

async function summaryPdf(profileId: string, taxYear: string): Promise<Blob> {
  const [liability, profiles] = await Promise.all([api.getTaxLiability(taxYear, profileId), api.getProfiles()])
  const summary = buildTaxSummary(liability, profiles.find((p) => p.id === profileId)?.name ?? profileId)
  const [{ pdf }, { TaxSummaryDocument }] = await Promise.all([
    import("@react-pdf/renderer"),
    import("./tax_summary_document"),
  ])
  return pdf(<TaxSummaryDocument summary={summary} />).toBlob()
}

export function TaxPackButton({ profileId, taxYear }: { profileId: string; taxYear: string }) {
  const currency = usePreferredCurrency()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function download(kind: PackKind) {
    setBusy(true)
    setError(null)
    try {
      const blob = kind === "full" ? await fullPackPdf(profileId, taxYear, currency) : await summaryPdf(profileId, taxYear)
      const url = URL.createObjectURL(blob)
      const link = document.createElement("a")
      link.href = url
      link.download = kind === "full" ? `fynance-tax-${profileId}-${taxYear}.pdf` : `fynance-tax-summary-${profileId}-${taxYear}.pdf`
      link.click()
      setTimeout(() => URL.revokeObjectURL(url), 10_000)
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <>
      {error && <span className="text-sm text-destructive" role="alert">{error}</span>}
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button size="sm" variant="outline" disabled={busy || !profileId} />}>
          <Download className="mr-1.5 h-4 w-4" />
          {busy ? "Preparing PDF..." : "Download PDF"}
          <ChevronDown className="ml-1.5 h-4 w-4" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-auto">
          <DropdownMenuItem onClick={() => void download("full")}>Full calculation</DropdownMenuItem>
          <DropdownMenuItem onClick={() => void download("summary")}>Summary</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </>
  )
}
