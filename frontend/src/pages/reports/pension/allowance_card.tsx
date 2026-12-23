import { useMemo, useRef, useState } from "react"
import { format, parseISO } from "date-fns"
import {
  Bar,
  CartesianGrid,
  ComposedChart,
  Legend,
  Line,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts"
import { ChartTooltip } from "@/components/charts"
import { useClampedTooltipPosition } from "@/components/charts/chart_tooltip"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { useRedactedFlag } from "@/hooks/use_redacted_flag"
import { fromCents, toCents } from "@/lib/money"
import { formatCurrency, formatCurrencyCompact } from "@/lib/utils"
import type { PensionIncomeSource } from "@/bindings/PensionIncomeSource"
import type { PensionReport } from "@/bindings/PensionReport"
import type { PensionYearReport } from "@/bindings/PensionYearReport"

const SOURCE_LABEL: Record<PensionIncomeSource, string> = {
  liability: "liability",
  user: "your figures",
  none: "not assessed",
}

function SourceBadge({ source }: { source: PensionIncomeSource }) {
  if (source === "none") {
    return (
      <Badge variant="outline" className="border-amber-400/60 text-[10px] text-amber-700 dark:text-amber-400">
        {SOURCE_LABEL.none}
      </Badge>
    )
  }
  return <Badge variant="outline" className="text-[10px]">{SOURCE_LABEL[source]}</Badge>
}

/** One year's row, with the taper working on an expandable detail row. */
function YearRow({
  year,
  currency,
  expanded,
  onToggle,
}: {
  year: PensionYearReport
  currency: string
  expanded: boolean
  onToggle: () => void
}) {
  const hasTaperFigures =
    year.taper.threshold_income != null || year.taper.adjusted_income != null
  return (
    <>
      <TableRow>
        <TableCell className="font-medium whitespace-nowrap">
          {year.tax_year}
          {hasTaperFigures && (
            <button
              type="button"
              onClick={onToggle}
              className="ml-2 text-xs text-muted-foreground underline decoration-dotted hover:text-foreground"
              aria-expanded={expanded}
            >
              {expanded ? "hide working" : "taper working"}
            </button>
          )}
        </TableCell>
        <TableCell className="text-right tabular-nums whitespace-nowrap">
          {year.allowance != null ? formatCurrency(year.allowance, currency) : "—"}
        </TableCell>
        <TableCell className="text-right tabular-nums whitespace-nowrap">
          {year.tapered_allowance != null ? formatCurrency(year.tapered_allowance, currency) : "—"}
        </TableCell>
        <TableCell>
          <SourceBadge source={year.taper.income_source} />
        </TableCell>
        <TableCell className="text-right tabular-nums whitespace-nowrap">
          {formatCurrency(year.input.total, currency)}
          {year.input.employee != null ? (
            <div className="text-xs text-muted-foreground">
              employee {formatCurrency(year.input.employee, currency)} · employer{" "}
              {formatCurrency(year.input.employer ?? "0", currency)}
            </div>
          ) : (
            <div className="text-xs text-muted-foreground">split not available</div>
          )}
        </TableCell>
        <TableCell className="text-right tabular-nums whitespace-nowrap">
          {year.unused != null ? formatCurrency(year.unused, currency) : "—"}
        </TableCell>
        <TableCell className="text-xs text-muted-foreground">
          {year.carry_forward_from.map((s) => (
            <span key={s.tax_year} className="block whitespace-nowrap">
              {s.tax_year}: {s.unused != null ? formatCurrency(s.unused, currency) : "—"}
            </span>
          ))}
        </TableCell>
      </TableRow>
      {expanded && (
        <TableRow className="hover:bg-transparent">
          <TableCell colSpan={7} className="bg-muted/30 text-xs text-muted-foreground">
            {year.taper.income_source === "none" ? (
              <>
                Taper not assessed: income was not computed for {year.tax_year}, so the standard allowance is
                shown and no taper is applied.
              </>
            ) : (
              <>
                Threshold income{" "}
                {year.taper.threshold_income != null
                  ? formatCurrency(year.taper.threshold_income, currency)
                  : "—"}
                {" · "}adjusted income{" "}
                {year.taper.adjusted_income != null
                  ? formatCurrency(year.taper.adjusted_income, currency)
                  : "—"}
                {" · "}reduction {formatCurrency(year.taper.reduction, currency)}.{" "}
                {year.taper.applies
                  ? "The taper applies: rate × (adjusted income − adjusted threshold), floored so the allowance never drops below the year's minimum."
                  : "Income is below the taper thresholds, so the allowance is untouched."}{" "}
                Source: {year.taper.income_source === "liability" ? "liability computation" : "your overrides"}.
              </>
            )}
          </TableCell>
        </TableRow>
      )}
    </>
  )
}

/** Current-year usage: bars per month, cumulative line against the two caps. */
function MonthlyChart({
  report,
}: {
  report: PensionReport
}) {
  useRedactedFlag()
  const containerRef = useRef<HTMLDivElement>(null)
  const { pos, onMouseMove, onMouseLeave } = useClampedTooltipPosition(containerRef)

  const currentYear = report.years[0]
  const tapered = currentYear.tapered_allowance
  const totalAvailable =
    tapered != null
      ? fromCents(toCents(tapered) + toCents(currentYear.carry_forward_available))
      : null

  const data = useMemo(() => {
    let cumulative = 0
    return currentYear.input.months.map((m) => {
      cumulative += toCents(m.amount)
      return {
        label: format(parseISO(`${m.month}-01`), "MMM"),
        Input: toCents(m.amount) / 100,
        Cumulative: cumulative / 100,
      }
    })
  }, [currentYear])

  return (
    <div ref={containerRef} onMouseMove={onMouseMove} onMouseLeave={onMouseLeave}>
      <ResponsiveContainer width="100%" height={280}>
        <ComposedChart data={data} margin={{ top: 8, right: 16, bottom: 0, left: 16 }}>
          <CartesianGrid strokeDasharray="3 3" vertical={false} className="stroke-border/50" />
          <XAxis
            dataKey="label"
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
            position={pos}
            wrapperStyle={{ pointerEvents: "none", zIndex: 50 }}
            isAnimationActive={false}
            cursor={false}
          />
          <Legend
            wrapperStyle={{ fontSize: "12px", paddingTop: "12px" }}
            formatter={(value) => <span className="text-muted-foreground text-xs">{value}</span>}
          />
          <Bar dataKey="Input" fill="#3b82f6" radius={[4, 4, 0, 0]} isAnimationActive={false} />
          <Line
            type="monotone"
            dataKey="Cumulative"
            stroke="#f97316"
            strokeWidth={2}
            dot={false}
            isAnimationActive={false}
          />
          {tapered != null && (
            <ReferenceLine
              y={toCents(tapered) / 100}
              stroke="#94a3b8"
              strokeDasharray="4 4"
              label={{ value: "Tapered allowance", position: "insideTopRight", fontSize: 11, fill: "#94a3b8" }}
            />
          )}
          {totalAvailable != null && (
            <ReferenceLine
              y={toCents(totalAvailable) / 100}
              stroke="#94a3b8"
              strokeDasharray="4 4"
              label={{ value: "Total available", position: "insideTopRight", fontSize: 11, fill: "#94a3b8" }}
            />
          )}
        </ComposedChart>
      </ResponsiveContainer>
      {tapered == null && (
        <p className="text-xs text-muted-foreground">
          The current year has no pension parameters, so there is no allowance line to compare against.
        </p>
      )}
    </div>
  )
}

export function AllowanceCard({ report }: { report: PensionReport }) {
  useRedactedFlag()
  const [expandedYear, setExpandedYear] = useState<string | null>(null)
  const currency = report.currency
  const available = report.available_now
  const currentYear = report.years[0]

  // The carry-forward that actually remains: this year's excess over its own
  // tapered allowance consumes it first (plan 33 D7), so the breakdown below
  // adds up to the total instead of overstating the carry-forward.
  const remainingCarryForward =
    available.total != null && available.this_year_unused != null
      ? fromCents(Math.max(0, toCents(available.total) - toCents(available.this_year_unused)))
      : available.carry_forward

  return (
    <div className="space-y-4">
      <Card>
        <CardContent className="py-5">
          <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">Free right now</p>
          <p className="mt-1 text-3xl font-semibold tabular-nums">
            {available.total != null ? formatCurrency(available.total, currency) : "Not available"}
          </p>
          {available.total != null && (
            <p className="mt-1 text-sm text-muted-foreground">
              {available.this_year_unused != null
                ? `${formatCurrency(available.this_year_unused, currency)} unused this year`
                : "This year's unused allowance is not available"}
              {" + "}
              {formatCurrency(remainingCarryForward, currency)} carry-forward remaining from the previous three years
            </p>
          )}
          {available.total != null &&
            toCents(available.total) === 0 &&
            toCents(currentYear.input.total) > 0 && (
              <p className="mt-2 text-sm text-amber-700 dark:text-amber-400">
                Contributions have used the full allowance and carry-forward. The excess-contribution charge is
                not computed here.
              </p>
            )}
          {report.excluded_transfers.rows.length > 0 && (
            <div className="mt-3 border-t pt-3">
              <p className="text-sm">
                <span className="font-medium">Excluded from input:</span>{" "}
                {formatCurrency(report.excluded_transfers.total, currency)} in transfer-ins, which do not count
                against the allowance.
              </p>
              <ul className="mt-1 space-y-0.5 text-xs text-muted-foreground">
                {report.excluded_transfers.rows.map((r, i) => (
                  // Date and amount alone can repeat; the index keeps the key unique.
                  <li key={i}>
                    {r.date} · {formatCurrency(r.amount, currency)} · {r.note}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Annual allowance by tax year</CardTitle>
        </CardHeader>
        <CardContent>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Tax year</TableHead>
                <TableHead className="text-right">Allowance</TableHead>
                <TableHead className="text-right">Tapered</TableHead>
                <TableHead>Income</TableHead>
                <TableHead className="text-right">Input</TableHead>
                <TableHead className="text-right">Unused</TableHead>
                <TableHead>Carry-forward from</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {report.years.map((year) => (
                <YearRow
                  key={year.tax_year}
                  year={year}
                  currency={currency}
                  expanded={expandedYear === year.tax_year}
                  onToggle={() =>
                    setExpandedYear(expandedYear === year.tax_year ? null : year.tax_year)
                  }
                />
              ))}
            </TableBody>
          </Table>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>
            Contributions this tax year{currentYear ? ` (${currentYear.tax_year})` : ""}
          </CardTitle>
        </CardHeader>
        <CardContent>
          {currentYear && <MonthlyChart report={report} />}
        </CardContent>
      </Card>
    </div>
  )
}