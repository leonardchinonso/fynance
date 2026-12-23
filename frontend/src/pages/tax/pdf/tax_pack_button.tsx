import { useState } from "react"
import { api } from "@/api/client"
import { usePreferredCurrency } from "@/context/preferred_currency_context"
import { Button } from "@/components/ui/button"
import { Download } from "lucide-react"
import { errorMessage } from "../tax_ui"
import { buildTaxPack } from "./tax_pack_data"

export function TaxPackButton({ profileId, taxYear }: { profileId: string; taxYear: string }) {
  const currency = usePreferredCurrency()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function download() {
    setBusy(true)
    setError(null)
    try {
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
      const blob = await pdf(<TaxPackDocument pack={pack} />).toBlob()
      const url = URL.createObjectURL(blob)
      const link = document.createElement("a")
      link.href = url
      link.download = `fynance-tax-${profileId}-${taxYear}.pdf`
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
      <Button size="sm" variant="outline" onClick={() => void download()} disabled={busy || !profileId}>
        <Download className="mr-1.5 h-4 w-4" />
        {busy ? "Preparing PDF..." : "Download PDF"}
      </Button>
    </>
  )
}
