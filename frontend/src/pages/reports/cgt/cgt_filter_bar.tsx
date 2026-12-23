import { useState } from "react"
import { format, parse } from "date-fns"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger } from "@/components/ui/select"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { Calendar } from "@/components/ui/calendar"
import type { Profile } from "@/types"
import type { CgtFilters, CgtPeriod } from "@/api/service"
import { useUrlFilters } from "@/hooks/use_url_filters"
import { useUrlState } from "@/hooks/use_url_state"
import type { CgtBandSelection } from "./band_headroom"
import {
  AS_AT,
  CUSTOM_RANGE,
  cgtPeriodParams,
  parseCgtBand,
  parseCgtPeriod,
  periodForPreset,
  presetOfPeriod,
} from "./cgt_url_params"

const TAX_YEAR_PRESETS = ["2025-26", "2024-25", "2023-24", "2022-23", "2021-22"] as const

interface CgtFilterBarProps {
  profiles: Profile[]
  loading: boolean
  /**
   * `bandSelection` is `null` when the user never touched the band control, so
   * the caller can leave the stored headroom figure alone rather than writing
   * this screen's default over it.
   */
  onGenerate: (filters: CgtFilters, bandSelection: CgtBandSelection | null) => void
}

export type { CgtBandSelection }

export function CgtFilterBar({ profiles, loading, onGenerate }: CgtFilterBarProps) {
  const { get, set } = useUrlState()
  const { profileId: urlProfileId, setProfileId: setUrlProfileId } = useUrlFilters()

  // Period, band and profile live in the URL (`period`, `start`, `end`, `band`, `profile`).
  // The band selector is converted into `allowable_income_remaining` on the
  // request rather than being a display flag: the server computes the tax, so
  // this changes what is asked for, not how the answer is drawn.
  //
  // `null` means the `band` param is absent: the user has not picked one. The
  // control still *shows* the higher-rate position, because one of the two has
  // to be drawn, but showing a default is not the user asking for it, so an
  // untouched selector sends nothing and the stored figure survives. That is
  // why an explicit `band=higher` is written to the URL rather than omitted.
  const period = parseCgtPeriod(get)
  const band = parseCgtBand(get("band"))
  const preset = presetOfPeriod(period)
  const profileId =
    urlProfileId && profiles.some((p) => p.id === urlProfileId)
      ? urlProfileId
      : (profiles[0]?.id ?? "")
  const canGenerate = !loading && profileId !== ""

  const setPeriod = (next: CgtPeriod) => set(cgtPeriodParams(next), { push: true })

  return (
    <div className="flex flex-wrap items-center gap-2 sm:gap-3">
      <Select value={preset} onValueChange={(v) => v && setPeriod(periodForPreset(v, period))}>
        <SelectTrigger className="w-[200px]">
          <span>{labelFor(preset)}</span>
        </SelectTrigger>
        <SelectContent>
          {TAX_YEAR_PRESETS.map((ty) => (
            <SelectItem key={ty} value={ty}>{`${ty} Tax Year`}</SelectItem>
          ))}
          <div className="my-1 border-t border-border" />
          <SelectItem value={CUSTOM_RANGE}>Custom range</SelectItem>
          <SelectItem value={AS_AT}>As at a date</SelectItem>
        </SelectContent>
      </Select>

      {period.kind === "range" && (
        <div className="flex items-center gap-1 text-sm text-muted-foreground">
          <DatePicker
            value={period.startDate}
            onChange={(startDate) => setPeriod({ ...period, startDate })}
          />
          <span>to</span>
          <DatePicker
            value={period.endDate}
            onChange={(endDate) => setPeriod({ ...period, endDate })}
          />
        </div>
      )}
      {period.kind === "as-at" && (
        <div className="flex items-center gap-1 text-sm text-muted-foreground">
          <DatePicker value={period.asAt} onChange={(asAt) => setPeriod({ ...period, asAt })} />
        </div>
      )}

      <Select value={profileId} onValueChange={(v) => v && setUrlProfileId(v)}>
        <SelectTrigger className="w-[160px]">
          <span className="truncate">
            {profiles.find((p) => p.id === profileId)?.name ?? "Select profile"}
          </span>
        </SelectTrigger>
        <SelectContent>
          {profiles.map((p) => (
            <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
          ))}
        </SelectContent>
      </Select>

      {/*
        `band ?? "higher"` is inlined at both render sites rather than being
        hoisted into a `shownBand` variable. The two are NOT interchangeable at
        the `onGenerate` call below: `band` stays null until the user actually
        picks something, and that null is what tells the server to leave the
        stored income figure alone. With a non-null fallback in scope, passing
        it there instead of `band` type-checks, reads naturally, and silently
        overwrites the user's saved headroom on every generate — so the safest
        thing is for no such variable to exist.

        The trigger is also labelled: it is a plain `span`, not a native select
        with an implicit name, and it materially changes a figure someone files.
      */}
      <Select value={band ?? "higher"} onValueChange={(v) => v && set({ band: v }, { push: true })}>
        <SelectTrigger className="w-[190px]" aria-label="Income tax band for this report">
          <span className="truncate">
            {(band ?? "higher") === "higher" ? "Higher/additional rate" : "Basic rate"}
          </span>
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="higher">Higher/additional rate</SelectItem>
          <SelectItem value="basic">Basic rate</SelectItem>
        </SelectContent>
      </Select>

      <Button
        className="ml-auto"
        onClick={() => onGenerate({ period, profileId }, band)}
        disabled={!canGenerate}
      >
        {loading ? "Generating…" : "Generate"}
      </Button>
    </div>
  )
}

function DatePicker({ value, onChange }: { value: string; onChange: (s: string) => void }) {
  const [open, setOpen] = useState(false)
  const date = parse(value, "yyyy-MM-dd", new Date())
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger className="hover:text-foreground hover:underline transition-colors cursor-pointer">
        {value}
      </PopoverTrigger>
      <PopoverContent className="w-auto p-0" align="start">
        <Calendar
          mode="single"
          selected={date}
          onSelect={(d) => {
            if (d) {
              onChange(format(d, "yyyy-MM-dd"))
              setOpen(false)
            }
          }}
          defaultMonth={date}
        />
      </PopoverContent>
    </Popover>
  )
}

function labelFor(preset: string): string {
  if (preset === CUSTOM_RANGE) return "Custom range"
  if (preset === AS_AT) return "As at a date"
  return `${preset} Tax Year`
}
