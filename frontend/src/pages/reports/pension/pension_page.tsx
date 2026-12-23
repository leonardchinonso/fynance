import { useMemo } from "react"
import { AlertTriangle } from "lucide-react"
import { format, parseISO } from "date-fns"
import { ukTaxYearForDate } from "@/api/cgt_filter_params"
import { usePensionReport, useProfilesData, useTaxConfig } from "@/hooks/data"
import { useUrlFilters } from "@/hooks/use_url_filters"
import { useUrlState } from "@/hooks/use_url_state"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Select, SelectContent, SelectItem, SelectTrigger } from "@/components/ui/select"
import { toCents } from "@/lib/money"
import { bandsFromConfig, buildForecast, defaultContribution, type IncomeTaxBands } from "./forecast"
import { AllowanceCard } from "./allowance_card"
import { ForecastCard, type ForecastDefaults, type ForecastParamKey, type ForecastParams } from "./forecast_card"

// Plan 33 D11 defaults. The contribution default is derived from the report
// (see `defaultContribution`); the rest are fixed.
const HORIZON_MONTHS = 120
const REAL_RETURN_PCT = 5
const RETIREMENT_AGE = 67

// Beyond these the value falls back to the default instead of rendering:
// 960 months keeps the chart bounded and 20% keeps the compounding sane.
const HORIZON_MAX = 960
const RETURN_MAX = 20

const MONEY_RE = /^\d+(\.\d{1,2})?$/
const NUMERIC_KEYS = new Set<ForecastParamKey>(["horizon", "ret", "age"])

/** A URL param value that is a plain non-negative decimal, or the fallback. */
function readMoney(raw: string, fallback: string): string {
  const trimmed = raw.trim()
  return trimmed !== "" && MONEY_RE.test(trimmed) ? trimmed : fallback
}

/** A URL param value that is a finite non-negative number within `max`, or the fallback. */
function readNumber(raw: string, fallback: number, max: number = Number.POSITIVE_INFINITY): number {
  if (raw.trim() === "") return fallback
  const n = Number(raw)
  return Number.isFinite(n) && n >= 0 && n <= max ? n : fallback
}

/** An optional URL number: null when absent or invalid (the param is omitted when unset). */
function readOptionalNumber(raw: string): number | null {
  if (raw.trim() === "") return null
  const n = Number(raw)
  return Number.isFinite(n) && n >= 0 ? n : null
}

export function PensionPage() {
  const { profileId: activeProfileId, setProfileId } = useUrlFilters()
  const [profilesData] = useProfilesData()
  const profilesSettled = profilesData.status === "succeeded" || profilesData.status === "reloading"
  const profiles = profilesSettled ? profilesData.value : []
  const noProfiles = profilesSettled && profiles.length === 0
  const activeIsValid = !!activeProfileId && profiles.some((p) => p.id === activeProfileId)
  const profileId = activeIsValid ? activeProfileId : (profiles[0]?.id ?? "")

  const [reportData, reloadReport] = usePensionReport(profileId)
  const report =
    reportData.status === "succeeded" || reportData.status === "reloading" ? reportData.value : undefined

  // The withdrawal bands are frozen at the report's current tax year (D12).
  const bandTaxYear = report?.current_tax_year ?? ukTaxYearForDate(new Date())
  const [taxConfigData] = useTaxConfig(bandTaxYear)
  const bands: IncomeTaxBands | null =
    taxConfigData.status === "succeeded" || taxConfigData.status === "reloading"
      ? bandsFromConfig(taxConfigData.value)
      : null

  // Forecast inputs live in the URL (plan 33 D10); defaults are omitted and
  // invalid values fall back silently.
  const url = useUrlState()
  const defaults = useMemo<ForecastDefaults>(() => {
    const contrib = defaultContribution(report?.years[0]?.input.months ?? [])
    return {
      contrib: contrib.value,
      contribBasis: contrib.basis,
      horizon: String(HORIZON_MONTHS),
      ret: String(REAL_RETURN_PCT),
      age: String(RETIREMENT_AGE),
      draw: "0",
      sp: "0",
      pot: report?.pot?.value ?? "0",
    }
  }, [report])

  const params = useMemo<ForecastParams>(
    () => ({
      contrib: readMoney(url.get("contrib"), defaults.contrib),
      horizon: readNumber(url.get("horizon"), Number(defaults.horizon), HORIZON_MAX),
      ret: readNumber(url.get("ret"), Number(defaults.ret), RETURN_MAX),
      age: readNumber(url.get("age"), Number(defaults.age)),
      draw: readMoney(url.get("draw"), defaults.draw),
      sp: readMoney(url.get("sp"), defaults.sp),
      pot: readMoney(url.get("pot"), defaults.pot),
      now: readOptionalNumber(url.get("now")),
    }),
    [url, defaults],
  )

  function onParamChange(key: ForecastParamKey, raw: string) {
    const trimmed = raw.trim()
    if (key === "now") {
      // Unset is the default: blank omits the param, a number stores normalised.
      if (trimmed === "" || (Number.isFinite(Number(trimmed)) && Number(trimmed) >= 0)) {
        url.set({ now: trimmed === "" ? null : String(Number(trimmed)) })
      }
      return
    }
    const numeric = NUMERIC_KEYS.has(key)
    const valid = numeric
      ? trimmed !== "" && Number.isFinite(Number(trimmed)) && Number(trimmed) >= 0
      : MONEY_RE.test(trimmed)
    // An invalid draft never lands in the URL: the input keeps the keystrokes
    // (its local draft) until the value is valid or the input blurs.
    if (!valid) return
    // Normalise numerics so "060" and "120.0" store as "60" and "120"; the
    // default is omitted from the URL, money compared in cents not strings.
    const effective = numeric ? String(Number(trimmed)) : trimmed
    const isDefault = numeric
      ? effective === defaults[key]
      : toCents(effective) === toCents(defaults[key])
    url.set({ [key]: isDefault ? null : effective })
  }

  const forecast = useMemo(() => {
    if (!report) return null
    return buildForecast(
      {
        startingPot: params.pot,
        monthlyContribution: params.contrib,
        horizonMonths: params.horizon,
        realReturnPct: params.ret,
        monthlyWithdrawal: params.draw,
        statePensionPerYear: params.sp,
        currentAge: params.now,
        retirementAge: params.age,
      },
      { lumpSumAllowance: report.lump_sum_allowance, bands },
    )
  }, [report, params, bands])

  const generatedLabel = report
    ? format(parseISO(`${report.generated_at}Z`), "d MMM yyyy 'at' HH:mm")
    : null

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="text-lg font-semibold">Pension report</h1>
        {profiles.length > 1 && (
          <Select value={profileId} onValueChange={(v) => v && setProfileId(v)}>
            <SelectTrigger className="w-[160px]" aria-label="Profile">
              <span>{profiles.find((p) => p.id === profileId)?.name ?? "Profile"}</span>
            </SelectTrigger>
            <SelectContent>
              {profiles.map((p) => (
                <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        {report && (
          <span className="text-sm text-muted-foreground">
            Tax year {report.current_tax_year} · generated {generatedLabel}
          </span>
        )}
      </div>

      {reportData.status === "failed" && (
        <Card className="border-amber-400/50 bg-amber-50 dark:bg-amber-950/30">
          <CardContent className="py-5">
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-600 dark:text-amber-400" />
              <div className="flex-1 space-y-2">
                <h3 className="text-sm font-semibold">Failed to load the pension report</h3>
                <p className="text-sm text-muted-foreground">{reportData.error}</p>
                <Button size="sm" variant="outline" onClick={reloadReport}>
                  Retry
                </Button>
              </div>
            </div>
          </CardContent>
        </Card>
      )}

      {noProfiles && (
        <Card>
          <CardContent className="py-5">
            <p className="text-sm text-muted-foreground">
              No profiles yet. Add a profile to see the pension report.
            </p>
          </CardContent>
        </Card>
      )}

      {(reportData.status === "loading" || reportData.status === "idle") && !noProfiles && (
        <p className="text-sm text-muted-foreground">Loading pension report…</p>
      )}

      {report && forecast && (
        <>
          {report.warnings.length > 0 && (
            <Card className="border-amber-400/50 bg-amber-50 dark:bg-amber-950/30">
              <CardContent className="py-4">
                <div className="flex items-start gap-3">
                  <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <ul className="list-disc space-y-1 pl-4 text-sm text-muted-foreground">
                    {report.warnings.map((w) => <li key={w}>{w}</li>)}
                  </ul>
                </div>
              </CardContent>
            </Card>
          )}

          <AllowanceCard report={report} />

          <ForecastCard
            report={report}
            forecast={forecast}
            params={params}
            defaults={defaults}
            onParamChange={onParamChange}
          />

          <p className="text-xs text-muted-foreground">
            England, Wales and Northern Ireland rules. The taper uses the current formula for every displayed
            year: relief at source and salary sacrifice are not adjusted for, and where a payslip carries no
            taxable-pay line (pay falls back to gross) net-pay contributions sit inside the threshold income.
            Carry-forward is shown but the excess-contribution charge is not computed; the money purchase
            annual allowance (10,000, 4,000 in 2022-23) is not modelled. Pension input is every positive
            transaction on a pension account, with noted transfer-ins excluded. The forecast is a real-terms
            illustration, not advice.
          </p>
        </>
      )}
    </div>
  )
}