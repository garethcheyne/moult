import { useRef, useState, type MouseEvent, type ReactNode } from 'react'
import type { Kind } from '../model'
import { size } from '../model'
import { Label } from './ui'

export type Column<T> = {
  title: string
  cell: (row: T) => ReactNode
  /** What to sort by. Without it the column can't be sorted. */
  sort?: (row: T) => number | string
  width?: number
  /** Numbers line up on the right. */
  end?: boolean
  /** Left out when the window is narrow. */
  extra?: boolean
}

type Props<T> = {
  /** Says what the table holds, for screen readers. */
  label: string
  rows: T[]
  id: (row: T) => string
  columns: Column<T>[]
  /** `locked` gives the reason a row can’t be ticked. */
  check?: { /** Used in place of “Select” for screen readers. */ verb?: string; name: (row: T) => string; on: (row: T) => boolean; locked: (row: T) => string | undefined; set: (rows: T[], on: boolean) => void }
  onMenu?: (e: MouseEvent, row: T) => void
  /** Show only this many until asked for the rest. */
  first?: number
}

/** The one table every page with a list uses. Rows start in the order given. */
export function Table<T>({ label, rows, id, columns, check, onMenu, first = Infinity }: Props<T>) {
  const [by, setBy] = useState<{ at: number; down: boolean } | null>(null)
  const [all, setAll] = useState(false)
  const last = useRef<string | null>(null)
  const key = by && columns[by.at]?.sort
  const sorted = key
    ? [...rows].sort((a, b) => {
        const [x, y] = [key(a), key(b)]
        const n = typeof x === 'number' && typeof y === 'number' ? x - y : String(x).localeCompare(String(y))
        return by.down ? -n : n
      })
    : rows
  const shown = all ? sorted : sorted.slice(0, first)
  const sortBy = (at: number) => setBy((old) => {
    // Sizes and dates start with the largest or newest, names with A.
    const down = !!rows.length && typeof columns[at].sort!(rows[0]) === 'number'
    return old?.at === at ? { at, down: !old.down } : { at, down }
  })
  const tick = (row: T, on: boolean, range: boolean) => {
    const free = shown.filter((r) => !check!.locked(r))
    const to = free.indexOf(row)
    const from = range ? free.findIndex((r) => id(r) === last.current) : -1
    last.current = id(row)
    check!.set(from < 0 ? [row] : free.slice(Math.min(from, to), Math.max(from, to) + 1), on)
  }
  return (
    <>
      <table aria-label={label} className={check && 'ticks'}>
        <colgroup>
          {check && <col style={{ width: 44 }} />}
          {columns.map((c, i) => <col key={i} className={c.extra ? 'extra' : undefined} style={{ width: c.width }} />)}
        </colgroup>
        <thead>
          <tr>
            {check && <th><span className="hidden">Selected</span></th>}
            {columns.map((c, i) => (
              <th key={i} scope="col" className={`${c.end ? 'end' : ''}${c.extra ? ' extra' : ''}`} aria-sort={by?.at === i ? (by.down ? 'descending' : 'ascending') : undefined}>
                {c.sort ? <button onClick={() => sortBy(i)}>{c.title}<span aria-hidden="true">{by?.at === i ? (by.down ? ' ↓' : ' ↑') : ''}</span></button> : c.title}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {shown.map((r) => {
            const why = check?.locked(r)
            const on = !!check && !why && check.on(r)
            return (
              <tr key={id(r)} className={on ? 'on' : undefined} onContextMenu={onMenu && ((e) => onMenu(e, r))}>
                {check && (
                  <td className="tick">
                    {why
                      ? <span title={why}><Lock /><span className="hidden">{why}</span></span>
                      : <label><input type="checkbox" aria-label={`${check.verb ?? 'Select'} ${check.name(r)}`} checked={on} onChange={(e) => tick(r, e.target.checked, (e.nativeEvent as globalThis.MouseEvent).shiftKey)} /></label>}
                  </td>
                )}
                {columns.map((c, i) => <td key={i} className={`${c.end ? 'end' : ''}${c.extra ? ' extra' : ''}`}>{c.cell(r)}</td>)}
              </tr>
            )
          })}
        </tbody>
      </table>
      {rows.length > first && <button className="plain more" onClick={() => setAll(!all)}>{all ? 'Show fewer' : `Show ${(rows.length - first).toLocaleString()} more`}</button>}
    </>
  )
}

/** A name, with what there is to say about it below. Empty notes are left out. */
export function Named({ name, tags, notes = [], path }: { name: ReactNode; tags?: ReactNode; notes?: (string | false | null | undefined)[]; path?: string | null }) {
  const text = notes.filter(Boolean).join(' · ')
  return (
    <>
      <span className="name">{name}{tags}</span>
      {text && <span className="meta">{text}</span>}
      {path && <span className="path">{path}</span>}
    </>
  )
}

/** A project's folder. The folders above it are faint, and shortened first when there's no room. */
export function Project({ name }: { name: string }) {
  const at = name.lastIndexOf('/') + 1
  return at ? <span className="project" title={name}><span className="above">{name.slice(0, at)}</span><span>{name.slice(at)}</span></span> : name
}

export const labelColumn = <T,>(kind: (row: T) => Kind): Column<T> => ({ title: 'Label', width: 164, cell: (r) => <Label kind={kind(r)} />, sort: (r) => kind(r) })
export const sizeColumn = <T,>(bytes: (row: T) => number, faint?: (row: T) => boolean): Column<T> => ({
  title: 'Size', width: 92, end: true, sort: bytes,
  cell: (r) => <span className={faint?.(r) ? 'num dim' : 'num'}>{size(bytes(r))}</span>,
})
export const actionColumn = <T,>(cell: (row: T) => ReactNode, width = 104): Column<T> => ({ title: '', width, end: true, cell })

const Lock = () => (
  <svg className="lock" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinejoin="round" aria-hidden="true">
    <rect x="3" y="7" width="10" height="7" rx="1.5" fill="currentColor" stroke="none" /><path d="M5.2 7V5a2.8 2.8 0 0 1 5.6 0v2" />
  </svg>
)
