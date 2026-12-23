import { useState } from "react"
import { api } from "@/api/client"
import type { ComputationStep } from "@/bindings/ComputationStep"
import type { TaxInputs } from "@/bindings/TaxInputs"
import type { TaxLiability } from "@/bindings/TaxLiability"
import { useTaxInputs, useTaxLiability } from "@/hooks/data"
import { isPositiveMoney } from "@/lib/money"
import { visitRemoteData } from "@/lib/remote_data"
import { cn } from "@/lib/utils"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from "@/components/ui/table"
import {
  BAND_LABEL, INCOME_TYPE_LABEL, ROUNDING_NOTE, SCOPE_NOTE, TREATMENT_LABEL, balanceLabel, paidLineAmount, ratePercent, stepLabel, treatmentRank,
} from "./liability_format"
import { Dash, MONEY_RE, Money, SectionError, errorMessage } from "./tax_ui"

const STEP_CLASS: Record<ComputationStep["kind"], string> = {
  income: "",
  deduction: "text-muted-foreground",
  subtotal: "font-medium border-t",
  tax: "",
  total: "font-semibold border-t-2",
  info: "text-muted-foreground italic",
}

function Steps({ liability }: { liability: TaxLiability }) {
  return (
    <section aria-label="Computation steps">
      <h3 className="mb-1 text-sm font-semibold">Working</h3>
      <ul className="text-sm">
        {liability.steps.map((s) => (
          <li key={s.key} className={cn("flex items-baseline justify-between gap-4 py-1", STEP_CLASS[s.kind])}>
            <span>
              {stepLabel(s)}
              {s.detail && <span className="block text-xs font-normal text-muted-foreground">{s.detail}</span>}
            </span>
            {s.amount !== undefined ? <Money amount={s.amount} currency={liability.currency} /> : <Dash />}
          </li>
        ))}
      </ul>
    </section>
  )
}

function Items({ liability }: { liability: TaxLiability }) {
  const items = [...liability.items].sort((a, b) => treatmentRank(a.treatment) - treatmentRank(b.treatment))
  return (
    <section aria-label="Income items">
      <h3 className="mb-1 text-sm font-semibold">Income items</h3>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Item</TableHead>
            <TableHead>Treatment</TableHead>
            <TableHead className="text-right">Amount</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {items.map((i) => {
            const left = i.treatment === "excluded" || i.treatment === "info"
            return (
              <TableRow key={`${i.key}-${i.source_id ?? ""}`} className={left ? "text-muted-foreground" : ""}>
                <TableCell>
                  {i.label}
                  {i.note && <span className="block text-xs">{i.note}</span>}
                </TableCell>
                <TableCell>
                  {i.treatment === "excluded"
                    ? <Badge variant="outline">Excluded</Badge>
                    : TREATMENT_LABEL[i.treatment]}
                </TableCell>
                <TableCell className={cn("text-right", i.treatment === "excluded" && "line-through")}>
                  <Money amount={i.amount} currency={liability.currency} />
                </TableCell>
              </TableRow>
            )
          })}
        </TableBody>
      </Table>
    </section>
  )
}

function Slices({ liability }: { liability: TaxLiability }) {
  if (liability.slices.length === 0) return null
  return (
    <section aria-label="Tax by band">
      <h3 className="mb-1 text-sm font-semibold">Tax by band</h3>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Income</TableHead>
            <TableHead>Band</TableHead>
            <TableHead className="text-right">Amount</TableHead>
            <TableHead className="text-right">Rate</TableHead>
            <TableHead className="text-right">Tax</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {liability.slices.map((s, i) => (
            <TableRow key={`${s.income_type}-${s.band}-${i}`}>
              <TableCell>{INCOME_TYPE_LABEL[s.income_type]}</TableCell>
              <TableCell>{BAND_LABEL[s.band]}</TableCell>
              <TableCell className="text-right"><Money amount={s.amount} currency={liability.currency} /></TableCell>
              <TableCell className="text-right">{ratePercent(s.rate)}</TableCell>
              <TableCell className="text-right"><Money amount={s.tax} currency={liability.currency} /></TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </section>
  )
}

function Cgt({ liability }: { liability: TaxLiability }) {
  const { cgt, currency } = liability
  return (
    <section aria-label="Capital gains tax" className="text-sm">
      <h3 className="mb-1 font-semibold">Capital gains tax</h3>
      {cgt.status === "unavailable" ? (
        <p className="text-muted-foreground">Not included: {cgt.reason ?? "the figures are unavailable."}</p>
      ) : cgt.status === "none" ? (
        <p className="text-muted-foreground">No chargeable gains this year.</p>
      ) : (
        <div className="flex justify-between"><span>CGT</span><Money amount={cgt.tax} currency={currency} /></div>
      )}
      <div className="mt-1 flex justify-between text-xs text-muted-foreground">
        <span>Basic-rate headroom derived from income above</span>
        <Money amount={cgt.derived_headroom} currency={currency} />
      </div>
      <div className="flex justify-between text-xs text-muted-foreground">
        <span>Headroom stored for the CGT report</span>
        <Money amount={cgt.stored_headroom} currency={currency} />
      </div>
    </section>
  )
}

function Balance({ liability }: { liability: TaxLiability }) {
  const { currency, outcome } = liability
  return (
    <section aria-label="Balance" className="space-y-1 text-sm">
      {liability.tax_paid.map((p) => (
        <div key={p.key} className="flex justify-between">
          <span className="text-muted-foreground">{p.label}</span>
          <Money amount={paidLineAmount(p.amount)} currency={currency} />
        </div>
      ))}
      <div className="flex justify-between border-t pt-1">
        <span>Total liability</span>
        <Money amount={liability.total_liability} currency={currency} />
      </div>
      <div className="flex justify-between">
        <span>Total tax paid</span>
        <Money amount={liability.total_paid} currency={currency} />
      </div>
      <div
        className={cn(
          "flex items-baseline justify-between rounded-md px-3 py-2 text-base font-semibold",
          outcome === "due" && "bg-destructive/10",
          outcome === "refund" && "bg-emerald-500/15",
          outcome === "nil" && "bg-muted",
        )}
      >
        <span>
          {balanceLabel(outcome)}
          {outcome === "due" && liability.balance_due_by && (
            <span className="block text-xs font-normal text-muted-foreground">Due by {liability.balance_due_by}</span>
          )}
        </span>
        <Money amount={outcome === "refund" ? liability.balance.replace(/^-/, "") : liability.balance} currency={currency} />
      </div>
    </section>
  )
}

function Callouts({ liability }: { liability: TaxLiability }) {
  const { payments_on_account: poa, student_loan: sl, currency } = liability
  return (
    <div className="space-y-2 text-sm">
      <div className="rounded-md border bg-muted/40 p-3">
        <div className="font-medium">Payments on account for next year</div>
        <p className="text-muted-foreground">{poa.reason}</p>
        {poa.required && (
          <p>
            Two payments of <Money amount={poa.each} currency={currency} /> on {poa.due_dates.join(" and ")}.
            Not included in the balance above.
          </p>
        )}
      </div>
      {(isPositiveMoney(sl.deducted_by_employer) || isPositiveMoney(sl.postgraduate_deducted_by_employer)) && (
        <div className="rounded-md border bg-muted/40 p-3">
          <div className="font-medium">Student loan</div>
          {isPositiveMoney(sl.deducted_by_employer) && (
            <div className="flex justify-between"><span>Deducted by employer</span><Money amount={sl.deducted_by_employer} currency={currency} /></div>
          )}
          {isPositiveMoney(sl.postgraduate_deducted_by_employer) && (
            <div className="flex justify-between"><span>Postgraduate loan deducted by employer</span><Money amount={sl.postgraduate_deducted_by_employer} currency={currency} /></div>
          )}
          <p className="text-muted-foreground">{sl.note}</p>
        </div>
      )}
    </div>
  )
}

function InputsForm({
  inputs, profileId, taxYear, onSaved,
}: { inputs: TaxInputs; profileId: string; taxYear: string; onSaved: () => void }) {
  const [atSource, setAtSource] = useState(inputs.tax_deducted_at_source)
  const [onAccount, setOnAccount] = useState(inputs.payments_on_account_paid)
  const [earlierYears, setEarlierYears] = useState(inputs.earlier_years_underpaid_in_code)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const valid = MONEY_RE.test(atSource) && MONEY_RE.test(onAccount) && MONEY_RE.test(earlierYears)

  async function save() {
    setSaving(true)
    setError(null)
    try {
      await api.putTaxInputs(profileId, taxYear, {
        brought_forward_losses: null,
        allowable_income_remaining: null,
        aea_claimed: null,
        tax_deducted_at_source: atSource,
        payments_on_account_paid: onAccount,
        earlier_years_underpaid_in_code: earlierYears,
      })
      onSaved()
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="flex flex-wrap items-end gap-3 text-sm">
      <label className="space-y-1">
        <span className="block text-xs text-muted-foreground">Tax deducted at source (interest, other)</span>
        <Input inputMode="decimal" className="w-44" value={atSource} onChange={(e) => setAtSource(e.target.value)} aria-invalid={!MONEY_RE.test(atSource)} />
      </label>
      <label className="space-y-1">
        <span className="block text-xs text-muted-foreground">Payments on account already made</span>
        <Input inputMode="decimal" className="w-44" value={onAccount} onChange={(e) => setOnAccount(e.target.value)} aria-invalid={!MONEY_RE.test(onAccount)} />
      </label>
      <label className="max-w-64 space-y-1">
        <span className="block text-xs text-muted-foreground">Underpaid tax for earlier years included in your tax code</span>
        <Input inputMode="decimal" className="w-44" value={earlierYears} onChange={(e) => setEarlierYears(e.target.value)} aria-invalid={!MONEY_RE.test(earlierYears)} />
      </label>
      <Button size="sm" variant="outline" disabled={!valid || saving} onClick={() => void save()}>
        {saving ? "Saving..." : "Save"}
      </Button>
      {error && <span className="text-destructive" role="alert">{error}</span>}
    </div>
  )
}

function Parameters({ liability }: { liability: TaxLiability }) {
  return (
    <details className="text-sm">
      <summary className="cursor-pointer font-semibold">Rates and allowances used</summary>
      <ul className="mt-1 space-y-0.5">
        {liability.parameters.map((p) => (
          <li key={p.key} className="flex justify-between gap-4">
            <span className="text-muted-foreground">{p.label}</span>
            {p.amount !== undefined
              ? <Money amount={p.amount} currency={liability.currency} />
              : <span>{p.rate !== undefined ? ratePercent(p.rate) : "-"}</span>}
          </li>
        ))}
      </ul>
    </details>
  )
}

export function LiabilityCard({ taxYear, profileId }: { taxYear: string; profileId: string }) {
  const [data, reload] = useTaxLiability(taxYear, profileId, !!profileId)
  const [inputsData, reloadInputs] = useTaxInputs(profileId, taxYear, !!profileId)
  return (
    <Card>
      <CardHeader>
        <CardTitle className="text-base">Tax computation for {taxYear}</CardTitle>
      </CardHeader>
      <CardContent className="space-y-5">
        {visitRemoteData(data, {
          notLoaded: () => (
            <div className="space-y-2" aria-busy="true">
              <div className="h-5 w-2/3 animate-pulse rounded bg-muted/60" />
              <div className="h-5 w-1/2 animate-pulse rounded bg-muted/60" />
            </div>
          ),
          failed: (error) => <SectionError error={error} onRetry={reload} />,
          hasValue: (liability) => (
            <>
              {liability.warnings.length > 0 && (
                <ul className="space-y-1 rounded-md border border-amber-500/40 bg-amber-500/10 p-3 text-sm">
                  {liability.warnings.map((w) => <li key={w}>{w}</li>)}
                </ul>
              )}
              <Items liability={liability} />
              <Steps liability={liability} />
              <Slices liability={liability} />
              <Cgt liability={liability} />
              <Balance liability={liability} />
              <Callouts liability={liability} />
              {inputsData.status === "succeeded" || inputsData.status === "reloading" ? (
                <InputsForm
                  key={`${inputsData.value.updated_at}`}
                  inputs={inputsData.value}
                  profileId={profileId}
                  taxYear={taxYear}
                  onSaved={() => { reload(); reloadInputs() }}
                />
              ) : null}
              <Parameters liability={liability} />
              <p className="text-xs text-muted-foreground">{ROUNDING_NOTE} {SCOPE_NOTE}</p>
            </>
          ),
        })}
      </CardContent>
    </Card>
  )
}
