import { useRef, useState } from "react"
import {
  CartesianGrid,
  Line,
  LineChart,
  ReferenceArea,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts"
import { ChartTooltip } from "@/components/charts"
import { useClampedTooltipPosition } from "@/components/charts/chart_tooltip"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { useRedactedFlag } from "@/hooks/use_redacted_flag"
import { toCents } from "@/lib/money"
import { formatCurrency, formatCurrencyCompact } from "@/lib/utils"
import type { PensionReport } from "@/bindings/PensionReport"
import {
  MAX_DRAWDOWN_MONTHS,
  formatYearsMonths,
  type ForecastResult,
} from "./forecast"

export type ForecastParamKey =
  | "contrib"
  | "horizon"
  | "ret"
  | "age"
  | "draw"
  | "sp"
  | "pot"
  | "now"

/** The D11 defaults the URL params fall back to; `contrib` is report-derived. */
export interface ForecastDefaults {
  contrib: string
  contribBasis: "six-month average" | "latest month" | "no data"
  horizon: string
  ret: string
  age: string
  draw: string
  sp: string
  pot: string
}

/** The effective forecast inputs: URL values where valid, defaults otherwise. */
export interface ForecastParams {
  contrib: string
  horizon: number
  ret: number
  age: number
  draw: string
  sp: string
  pot: string
  /** Current age, or null when unset: the marker then sits at the horizon. */
  now: number | null
}

interface ForecastCardProps {
  report: PensionReport
  forecast: ForecastResult
  params: ForecastParams
  defaults: ForecastDefaults
  onParamChange: (key: ForecastParamKey, raw: string) => void
}

function Field({
  id,
  label,
  hint,
  children,
}: {
  id: string
  label: string
  hint?: React.ReactNode
  children: React.ReactNode
}) {
  return (
    <div className="space-y-1">
      <label htmlFor={id} className="block text-xs font-medium text-muted-foreground">
        {label}
      </label>
      {children}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  )
}

/**
 * One forecast input. The draft string is what the user has typed; the URL
 * (and so `params`) only moves when the draft is valid, so typing "1234.5"
 * key by key is not fought by mid-string validation. Blurring drops the
 * draft, snapping an invalid one back to the last valid value.
 */
function ParamInput({
  id,
  paramKey,
  display,
  drafts,
  setDrafts,
  onParamChange,
  inputMode,
}: {
  id: string
  paramKey: ForecastParamKey
  display: string
  drafts: Partial<Record<ForecastParamKey, string>>
  setDrafts: React.Dispatch<React.SetStateAction<Partial<Record<ForecastParamKey, string>>>>
  onParamChange: (key: ForecastParamKey, raw: string) => void
  inputMode: "decimal" | "numeric"
}) {
  return (
    <Input
      id={id}
      value={drafts[paramKey] ?? display}
      onChange={(e) => {
        setDrafts((d) => ({ ...d, [paramKey]: e.target.value }))
        onParamChange(paramKey, e.target.value)
      }}
      onBlur={() =>
        setDrafts((d) => {
          if (!(paramKey in d)) return d
          const next = { ...d }
          delete next[paramKey]
          return next
        })
      }
      inputMode={inputMode}
      className="tabular-nums"
    />
  )
}

/** Pot over accumulation and drawdown with the retirement marker. */
function PotChart({
  forecast,
  retirementLabel,
}: {
  forecast: ForecastResult
  retirementLabel: string
}) {
  useRedactedFlag()
  const containerRef = useRef<HTMLDivElement>(null)
  const { pos, onMouseMove, onMouseLeave } = useClampedTooltipPosition(containerRef)

  const lastMonth = forecast.points[forecast.points.length - 1].month
  const step = lastMonth > 240 ? 60 : lastMonth > 120 ? 24 : 12
  const ticks: number[] = []
  for (let m = 0; m < lastMonth; m += step) ticks.push(m)
  ticks.push(lastMonth)

  return (
    <div ref={containerRef} onMouseMove={onMouseMove} onMouseLeave={onMouseLeave}>
      <ResponsiveContainer width="100%" height={300}>
        <LineChart data={forecast.points} margin={{ top: 8, right: 16, bottom: 0, left: 16 }}>
          <CartesianGrid strokeDasharray="3 3" vertical={false} className="stroke-border/50" />
          <XAxis
            dataKey="month"
            type="number"
            domain={[0, lastMonth]}
            ticks={ticks}
            tickFormatter={(m) => (m === 0 ? "now" : `${m / 12}y`)}
            tick={{ fontSize: 12 }}
            className="fill-muted-foreground text-xs"
            tickLine={false}
            axisLine={false}
          />
          <YAxis
            width={64}
            tick={{ fontSize: 12 }}
            className="fill-muted-foreground text-xs"
            tickLine={false}
            axisLine={false}
            tickFormatter={(v) => formatCurrencyCompact(v)}
          />
          <Tooltip
            content={<ChartTooltip />}
            labelFormatter={(m) => `Month ${m}`}
            position={pos}
            wrapperStyle={{ pointerEvents: "none", zIndex: 50 }}
            isAnimationActive={false}
          />
          {lastMonth > forecast.retirement.month && (
            <ReferenceArea
              x1={forecast.retirement.month}
              x2={lastMonth}
              fill="#94a3b8"
              fillOpacity={0.06}
              strokeOpacity={0}
            />
          )}
          <ReferenceLine
            x={forecast.retirement.month}
            stroke="#94a3b8"
            strokeDasharray="4 4"
            label={{
              value: retirementLabel,
              position: "insideTopRight",
              fontSize: 11,
              fill: "#94a3b8",
            }}
          />
          <Line
            type="monotone"
            dataKey="pot"
            name="Pot"
            stroke="#3b82f6"
            strokeWidth={2}
            dot={false}
            isAnimationActive={false}
          />
        </LineChart>
      </ResponsiveContainer>
    </div>
  )
}

export function ForecastCard({ report, forecast, params, defaults, onParamChange }: ForecastCardProps) {
  useRedactedFlag()
  const [drafts, setDrafts] = useState<Partial<Record<ForecastParamKey, string>>>({})
  const currency = report.currency
  const retirement = forecast.retirement
  const withdrawalTax = forecast.withdrawalTax

  // An age claim on the marker only when the marker is age-derived; without
  // a current age it sits at the horizon month and says nothing about age.
  const retirementLabel =
    params.now != null ? `Retires at ${params.age}` : `Retirement (month ${retirement.month})`

  const contribHint =
    toCents(params.contrib) === toCents(defaults.contrib)
      ? defaults.contribBasis === "six-month average"
        ? `Default: ${formatCurrency(defaults.contrib, currency)} a month, the average of the last six months with contributions in ${report.current_tax_year}.`
        : defaults.contribBasis === "latest month"
          ? `Default: ${formatCurrency(defaults.contrib, currency)} a month, the most recent month with contributions.`
          : "No contributions recorded this year yet; set the monthly contribution."
      : undefined

  const potHint =
    toCents(params.pot) === toCents(defaults.pot)
      ? report.pot?.value != null
        ? `From your pension accounts${report.pot.as_of ? ` (as of ${report.pot.as_of})` : ""}: ${report.pot.accounts
            .map((a) => `${a.name} ${a.value != null ? formatCurrency(a.value, a.currency) : "no balance"}`)
            .join(", ")}.`
        : "No pension balance found. Set a starting pot."
      : report.pot?.value != null
        ? `Override; the report's pot is ${formatCurrency(report.pot.value, currency)}.`
        : undefined

  const horizonHint =
    retirement.month > params.horizon
      ? `${formatYearsMonths(params.horizon)} of contributions, then growth to the retirement marker.`
      : `${formatYearsMonths(Math.min(params.horizon, retirement.month))} of contributions, ending at the retirement marker.`

  return (
    <Card>
      <CardHeader>
        <CardTitle>Forecast in today's money</CardTitle>
        <p className="text-xs text-muted-foreground">
          Real (after-inflation) illustration from the current pot to retirement and through drawdown.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <Field id="pension-contrib" label="Monthly contribution" hint={contribHint}>
            <ParamInput
              id="pension-contrib"
              paramKey="contrib"
              display={params.contrib}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="decimal"
            />
          </Field>
          <Field id="pension-horizon" label="Horizon (months)" hint={horizonHint}>
            <ParamInput
              id="pension-horizon"
              paramKey="horizon"
              display={String(params.horizon)}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="numeric"
            />
          </Field>
          <Field id="pension-ret" label="Real return %" hint="After inflation.">
            <ParamInput
              id="pension-ret"
              paramKey="ret"
              display={String(params.ret)}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="decimal"
            />
          </Field>
          <Field
            id="pension-age"
            label="Retirement age"
            hint="Age at the marker; with Current age it places the marker."
          >
            <ParamInput
              id="pension-age"
              paramKey="age"
              display={String(params.age)}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="numeric"
            />
          </Field>
          <Field
            id="pension-now"
            label="Current age"
            hint="Blank keeps the marker at the contribution horizon."
          >
            <ParamInput
              id="pension-now"
              paramKey="now"
              display={params.now != null ? String(params.now) : ""}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="numeric"
            />
          </Field>
          <Field id="pension-draw" label="Monthly withdrawal" hint="0 switches drawdown off.">
            <ParamInput
              id="pension-draw"
              paramKey="draw"
              display={params.draw}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="decimal"
            />
          </Field>
          <Field
            id="pension-sp"
            label="State pension per year"
            hint="0 switches it off. Consumes the personal allowance first."
          >
            <ParamInput
              id="pension-sp"
              paramKey="sp"
              display={params.sp}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="decimal"
            />
          </Field>
          <Field id="pension-pot" label="Starting pot" hint={potHint}>
            <ParamInput
              id="pension-pot"
              paramKey="pot"
              display={params.pot}
              drafts={drafts}
              setDrafts={setDrafts}
              onParamChange={onParamChange}
              inputMode="decimal"
            />
          </Field>
        </div>

        <PotChart forecast={forecast} retirementLabel={retirementLabel} />

        <div className="grid gap-4 sm:grid-cols-2">
          <div>
            <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">At retirement</p>
            <dl className="mt-2 space-y-1.5 text-sm">
              <div className="flex justify-between gap-3">
                <dt className="text-muted-foreground">
                  Pot (month {retirement.month}
                  {params.now != null ? `, age ${params.age}` : ""})
                </dt>
                <dd className="tabular-nums font-medium">
                  {formatCurrency(retirement.potBeforeTaxFreeCash, currency)}
                </dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="text-muted-foreground">
                  Tax-free cash
                  {retirement.cappedByAllowance
                    ? ` (capped at the ${formatCurrency(report.lump_sum_allowance ?? "0", currency)} lump-sum allowance)`
                    : report.lump_sum_allowance != null
                      ? " (25% of the pot, under the lump-sum allowance)"
                      : " (25% of the pot)"}
                </dt>
                <dd className="tabular-nums font-medium">{formatCurrency(retirement.taxFreeCash, currency)}</dd>
              </div>
              <div className="flex justify-between gap-3">
                <dt className="text-muted-foreground">Pot after tax-free cash</dt>
                <dd className="tabular-nums font-medium">
                  {formatCurrency(retirement.potAfterTaxFreeCash, currency)}
                </dd>
              </div>
            </dl>
          </div>

          <div>
            <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
              Withdrawal tax, first year
            </p>
            {withdrawalTax != null ? (
              <dl className="mt-2 space-y-1.5 text-sm">
                <div className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">Annual withdrawals</dt>
                  <dd className="tabular-nums font-medium">
                    {formatCurrency(withdrawalTax.annualWithdrawal, currency)}
                  </dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">State pension (consumes the allowance first)</dt>
                  <dd className="tabular-nums font-medium">
                    {formatCurrency(withdrawalTax.statePension, currency)}
                  </dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">Personal allowance left for withdrawals</dt>
                  <dd className="tabular-nums font-medium">
                    {formatCurrency(withdrawalTax.personalAllowanceLeft, currency)}
                  </dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">Taxable withdrawals</dt>
                  <dd className="tabular-nums font-medium">{formatCurrency(withdrawalTax.taxable, currency)}</dd>
                </div>
                <div className="flex justify-between gap-3">
                  <dt className="text-muted-foreground">Tax at the {report.current_tax_year} bands</dt>
                  <dd className="tabular-nums font-medium">{formatCurrency(withdrawalTax.tax, currency)}</dd>
                </div>
                {withdrawalTax.effectiveRate != null && (
                  <div className="flex justify-between gap-3">
                    <dt className="text-muted-foreground">Effective rate</dt>
                    <dd className="tabular-nums font-medium">
                      {(withdrawalTax.effectiveRate * 100).toFixed(1)}%
                    </dd>
                  </div>
                )}
              </dl>
            ) : toCents(params.draw) > 0 ? (
              <p className="mt-2 text-sm text-muted-foreground">
                Withdrawal tax is not priced: the current year's income bands are not available.
              </p>
            ) : (
              <p className="mt-2 text-sm text-muted-foreground">
                No withdrawal modelled. Set a monthly withdrawal to price drawdown tax against the{" "}
                {report.current_tax_year} bands.
              </p>
            )}
            {forecast.depletedMonth != null && (
              <p className="mt-2 text-sm text-muted-foreground">
                The pot runs out in month {forecast.depletedMonth} ({formatYearsMonths(forecast.depletedMonth)}{" "}
                from now).
              </p>
            )}
            {forecast.drawdownCapped && (
              <p className="mt-2 text-sm text-muted-foreground">
                The pot lasts beyond the {MAX_DRAWDOWN_MONTHS / 12}-year drawdown window.
              </p>
            )}
          </div>
        </div>

        <p className="text-xs text-muted-foreground">
          Assumptions: bands frozen at {report.current_tax_year} values; the state pension consumes the personal
          allowance first and its own tax is not modelled; the personal-allowance taper above £100,000 of income
          and the state pension&#39;s interaction with the bands are not modelled; no sequence-of-returns
          modelling; drawdown stops when the pot reaches zero; figures are real (after inflation).
        </p>
      </CardContent>
    </Card>
  )
}