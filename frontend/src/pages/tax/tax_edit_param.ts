/**
 * The Tax page's `?edit=` param: which editor dialog is open.
 *
 *   source/<id>              edit an income source
 *   source/new               add an income source
 *   record/<source>/<id>     edit a record
 *   record/<source>/new      add a record to a source
 *   check/<source>           the source's check for the page's tax year
 *   mapping/<source>         expense-category mapping for a business source
 *
 * Ids are UUIDs, so `new` never collides with a real one. Each id segment is
 * percent-encoded so an id containing `/` still round-trips.
 */
export type EditParam =
  | { kind: "source"; sourceId: string | null }
  | { kind: "record"; sourceId: string; recordId: string | null }
  | { kind: "check"; sourceId: string }
  | { kind: "mapping"; sourceId: string }

const NEW = "new"

function decode(segment: string): string | null {
  if (segment === "") return null
  try {
    return decodeURIComponent(segment)
  } catch {
    return null
  }
}

/** The dialog a `?edit=` value names, or `null` for a missing or malformed value. */
export function parseEditParam(raw: string | null): EditParam | null {
  if (!raw) return null
  const [kind, ...segments] = raw.split("/")
  const ids = segments.map(decode)
  if (ids.some((id) => id === null)) return null
  const [first, second] = ids as string[]

  switch (kind) {
    case "source":
      return ids.length === 1 ? { kind, sourceId: first === NEW ? null : first } : null
    case "record":
      return ids.length === 2 ? { kind, sourceId: first, recordId: second === NEW ? null : second } : null
    case "check":
    case "mapping":
      return ids.length === 1 ? { kind, sourceId: first } : null
    default:
      return null
  }
}

/** The `?edit=` value for a dialog; the inverse of {@link parseEditParam}. */
export function serializeEditParam(edit: EditParam): string {
  const id = (value: string | null) => (value === null ? NEW : encodeURIComponent(value))
  switch (edit.kind) {
    case "source":
      return `source/${id(edit.sourceId)}`
    case "record":
      return `record/${id(edit.sourceId)}/${id(edit.recordId)}`
    case "check":
    case "mapping":
      return `${edit.kind}/${id(edit.sourceId)}`
  }
}
