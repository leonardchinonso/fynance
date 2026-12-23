import { useState } from "react"
import { api } from "@/api/client"
import type { IncomeRecord } from "@/bindings/IncomeRecord"
import type { RsuVestSummary } from "@/bindings/RsuVestSummary"
import type { VestCandidate } from "@/bindings/VestCandidate"
import { useVestCandidates } from "@/hooks/data"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import {
  Table, TableBody, TableCell, TableHead, TableHeader, TableRow,
} from "@/components/ui/table"
import { ConfirmDialog } from "@/components/confirm_dialog"
import { alignedPricePerShare, lineItemToInput, recordMonth } from "./tax_helpers"
import { Money, errorMessage } from "./tax_ui"

function MatchBadge({ status }: { status: RsuVestSummary["status"] }) {
  if (status === "matched") {
    return (
      <Badge variant="secondary" className="bg-emerald-500/15 text-emerald-700 dark:text-emerald-400">
        Matched
      </Badge>
    )
  }
  if (status === "mismatch") return <Badge variant="destructive">Mismatch</Badge>
  return <Badge variant="outline">Not linked</Badge>
}

function candidateLabel(c: VestCandidate): string {
  return `${c.symbol} ${c.date}, ${c.quantity} sh`
}

function signed(amount: string | undefined): string {
  const n = Number(amount)
  if (!amount || !Number.isFinite(n)) return ""
  return `${n > 0 ? "+" : ""}${n.toFixed(2)}`
}

function sameIds(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((id) => b.includes(id))
}

function RsuRow({
  rsu, record, ordinal, currency, onChanged,
}: {
  rsu: RsuVestSummary
  record: IncomeRecord | undefined
  ordinal: number
  currency: string
  onChanged: () => void
}) {
  const [candidates, reloadCandidates] = useVestCandidates(rsu.record_id)
  const [aligning, setAligning] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState<string[]>([])
  const list = candidates.status === "succeeded" || candidates.status === "reloading" ? candidates.value : []
  const linked = list.filter((c) => rsu.investment_event_ids.includes(c.investment_event_id))
  // Lines are matched by position: a record update gives every line a new id.
  const line = (record?.line_items ?? []).filter((i) => i.line_type === "rsu_vest_value")[ordinal]
  const suggestedIds = new Set(list.filter((c) => line && c.line_item_id === line.id).map((c) => c.investment_event_id))
  const suggested = [...suggestedIds]
  const linkedElsewhere = new Set(
    (record?.line_items ?? []).filter((i) => i !== line).flatMap((i) => i.investment_event_ids),
  )
  const eventTotal = Number(rsu.event_value)
  const alignedPrices = linked.map((c) => alignedPricePerShare(c.price_per_share, rsu.event_value ?? "", rsu.vest_value))
  const canAlign = linked.length === rsu.investment_event_ids.length && linked.length > 0 &&
    Number.isFinite(eventTotal) && alignedPrices.every((p) => p !== null)

  async function link(eventIds: string[]): Promise<boolean> {
    if (!record || !line) return false
    setBusy(true)
    setError(null)
    try {
      await api.updateIncomeRecord(record.id, {
        line_items: record.line_items.map((i) => ({
          ...lineItemToInput(i),
          investment_event_ids: i === line ? eventIds : i.investment_event_ids,
        })),
      })
      reloadCandidates()
      onChanged()
      return true
    } catch (err) {
      setError(errorMessage(err))
      return false
    } finally {
      setBusy(false)
    }
  }

  function toggle(eventId: string, on: boolean) {
    setDraft((ids) => (on ? [...ids.filter((id) => id !== eventId), eventId] : ids.filter((id) => id !== eventId)))
  }

  function onOpenChange(next: boolean) {
    if (next) setDraft(rsu.investment_event_ids)
    setOpen(next)
  }

  async function apply() {
    if (await link(draft)) setOpen(false)
  }

  async function align() {
    if (!canAlign) return
    setBusy(true)
    setError(null)
    try {
      for (const [n, c] of linked.entries()) {
        await api.updateInvestment(c.investment_event_id, {
          event_type: null, symbol: null, date: null, quantity: null, price_per_share: alignedPrices[n],
          fee: null, currency: null, fee_currency: null, notes: null,
        })
      }
      setAligning(false)
      reloadCandidates()
      onChanged()
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <TableRow>
      <TableCell className="whitespace-nowrap">{record ? recordMonth(record) : "-"}</TableCell>
      <TableCell className="text-right"><Money amount={rsu.vest_value} currency={currency} /></TableCell>
      <TableCell>
        <div className="flex flex-wrap items-center gap-2">
          <Popover open={open} onOpenChange={onOpenChange}>
            <PopoverTrigger render={<Button variant="outline" size="sm" disabled={busy} className="w-[200px] max-w-full justify-start" />}>
              <span className="truncate">
                {rsu.investment_event_ids.length
                  ? `${rsu.investment_event_ids.length} vest event${rsu.investment_event_ids.length === 1 ? "" : "s"} linked`
                  : "Link vest events"}
              </span>
            </PopoverTrigger>
            <PopoverContent align="start" className="w-80">
              {candidates.status === "failed" && (
                <p className="text-xs text-destructive">Could not load vest events: {candidates.error}</p>
              )}
              {(candidates.status === "loading" || candidates.status === "idle") && (
                <p className="text-xs text-muted-foreground">Loading vest events...</p>
              )}
              {list.length === 0 && (candidates.status === "succeeded" || candidates.status === "reloading") && (
                <p className="text-xs text-muted-foreground">No vest events nearby.</p>
              )}
              {list.map((c) => (
                <label key={c.investment_event_id} className="flex items-center gap-2 text-xs">
                  <Checkbox
                    checked={draft.includes(c.investment_event_id)}
                    disabled={busy || linkedElsewhere.has(c.investment_event_id)}
                    onCheckedChange={(on) => toggle(c.investment_event_id, on === true)}
                  />
                  <span className="flex-1">
                    {candidateLabel(c)}
                    {suggestedIds.has(c.investment_event_id) && (
                      <Badge variant="outline" className="ml-1.5">Suggested</Badge>
                    )}
                  </span>
                  <Money amount={c.value_gbp} currency={currency} />
                </label>
              ))}
              {error && <p className="text-xs text-destructive">{error}</p>}
              <div className="flex justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={() => setOpen(false)}>Cancel</Button>
                <Button
                  size="sm"
                  disabled={busy || sameIds(draft, rsu.investment_event_ids)}
                  onClick={() => void apply()}
                >
                  Apply
                </Button>
              </div>
            </PopoverContent>
          </Popover>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy || suggested.length === 0}
            title={suggested.length ? undefined : "No suggested events for this line"}
            onClick={() => void link(suggested)}
          >
            Link suggested
          </Button>
        </div>
        {error && <p className="mt-1 text-xs text-destructive">{error}</p>}
      </TableCell>
      <TableCell className="text-right">
        {rsu.event_value ? (
          <>
            <Money amount={rsu.event_value} currency={currency} />
            <div className="text-xs text-muted-foreground">
              {rsu.investment_event_ids.length} linked, {signed(rsu.difference)} vs payslip
            </div>
          </>
        ) : <span className="text-muted-foreground">-</span>}
      </TableCell>
      <TableCell><MatchBadge status={rsu.status} /></TableCell>
      <TableCell className="text-right">
        {rsu.status === "mismatch" && (
          <Button
            variant="outline"
            size="sm"
            disabled={!canAlign || busy}
            title={canAlign ? undefined : "A linked vest event is not among the nearby candidates"}
            onClick={() => { setError(null); setAligning(true) }}
          >
            Align cost basis
          </Button>
        )}
      </TableCell>
      <ConfirmDialog
        open={aligning}
        onOpenChange={setAligning}
        title="Align cost basis?"
        confirmLabel="Align"
        busyLabel="Aligning..."
        busy={busy}
        error={error}
        onConfirm={() => void align()}
      >
        Scales the price per share of {linked.length} linked vest event{linked.length === 1 ? "" : "s"} by{" "}
        {(Number(rsu.vest_value) / eventTotal).toFixed(4)}, so together they match the{" "}
        <Money amount={rsu.vest_value} currency={currency} /> taxed as pay. Capital gains figures that use these events will change.
      </ConfirmDialog>
    </TableRow>
  )
}

export function RsuTable({
  rsu, records, currency, onChanged,
}: {
  rsu: RsuVestSummary[]
  records: IncomeRecord[]
  currency: string
  onChanged: () => void
}) {
  if (rsu.length === 0) return null
  return (
    <div className="space-y-2">
      <h3 className="text-sm font-medium">RSU vests</h3>
      <div className="overflow-x-auto">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Month</TableHead>
              <TableHead className="text-right">Taxed as pay</TableHead>
              <TableHead>Vest event</TableHead>
              <TableHead className="text-right">Event value</TableHead>
              <TableHead>Status</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {rsu.map((r, n) => {
              const ordinal = rsu.slice(0, n).filter((x) => x.record_id === r.record_id).length
              return (
              <RsuRow
                key={`${r.record_id}:${ordinal}`}
                rsu={r}
                ordinal={ordinal}
                record={records.find((rec) => rec.id === r.record_id)}
                currency={currency}
                onChanged={onChanged}
              />
              )
            })}
          </TableBody>
        </Table>
      </div>
    </div>
  )
}
