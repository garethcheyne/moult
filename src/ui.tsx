import { useEffect, useRef, type MouseEvent, type ReactNode } from 'react'
import type { Target } from './Menu'
import { LABEL, size, type Item, type Kind, type Owned, type owners } from './model'

/** What every view needs to select things and show them in Explorer. */
export type Ctx = {
  /** IDs of the items selected for cleaning. */
  selected: ReadonlySet<string>
  toggleItems: (i: Item[]) => void
  reveal: (path: string) => void
  menu: (e: MouseEvent, t: Target) => void
  apps: ReturnType<typeof owners>
  /** Confirms, then removes several at once. */
  removeMany: (t: Target[], forGood: boolean) => void
  busy: boolean
  /** Opens the review for these items. */
  clean: (items: Item[]) => void
  /** The left and right of the bottom bar, for a page with its own actions. */
  bar: HTMLElement | null
  /** Set for a server's disk, which can only be looked at: its name among the measured disks. */
  place?: string
}

export const AppTag = ({ app }: { app: Owned }) => <small className={app.missing ? 'app missing' : 'app'}>{app.app}{app.missing && ', may be left over'}</small>
export const Dot = ({ kind }: { kind: Kind }) => <i className={`dot ${kind}`} />
export const Key = ({ kinds = Object.keys(LABEL) as Kind[] }: { kinds?: Kind[] }) => (
  <div className="key">
    {kinds.map((k) => <span key={k}><Dot kind={k} />{k === 'other' ? 'Other files' : LABEL[k]}</span>)}
  </div>
)

/** The one row every list page uses: tick box, name, what it is, size, action. */
export function ListRow({ name, tags, kind, facts, bytes, faint, check, action, wide, onMenu }: {
  name: string
  tags?: ReactNode
  kind: Kind
  /** Shown after the safety label. Empty ones are left out. */
  facts: (string | false | null | undefined)[]
  bytes: number
  faint?: boolean
  /** `locked` says it can’t be ticked. Leave out for rows that are never ticked. */
  check?: { on: boolean; locked?: boolean; set: (on: boolean, range: boolean) => void }
  action?: ReactNode
  /** Leaves room for several buttons. */
  wide?: boolean
  onMenu?: (e: MouseEvent) => void
}) {
  const on = !!check?.on && !check.locked
  return (
    <div className={`row pick${on ? ' on' : ''}${wide ? ' wide' : ''}`} onContextMenu={onMenu}>
      {check
        ? <label><input type="checkbox" aria-label={`Select ${name}`} disabled={check.locked} checked={on} onChange={(e) => check.set(e.target.checked, (e.nativeEvent as globalThis.MouseEvent).shiftKey)} /></label>
        : <span />}
      <div>
        <span className="name">{name}{tags}</span>
        <span className="meta"><Dot kind={kind} />{[kind !== 'other' && LABEL[kind], ...facts].filter(Boolean).join(' · ')}</span>
      </div>
      <span className={faint ? 'num dim' : 'num'}>{size(bytes)}</span>
      {action ?? <span />}
    </div>
  )
}

export function Dialog({ title, locked, onClose, children }: { title: string; locked?: boolean; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = ref.current!
    if (!d.open) d.showModal()
  }, [])
  return <dialog ref={ref} aria-label={title} onCancel={(e) => locked && e.preventDefault()} onClose={onClose}><div><h2>{title}</h2>{children}</div></dialog>
}
