import { useEffect, useRef, type MouseEvent, type ReactNode } from 'react'
import type { Target } from './Menu'
import { LABEL, byKind, gains, size, type Item, type Kind, type Owned, type owners } from '../model'

/** What every view needs to select things and show them in Explorer. */
export type Ctx = {
  /** IDs of the items selected for cleaning. */
  selected: ReadonlySet<string>
  toggleItems: (i: Item[]) => void
  setItems: (i: Item[], on: boolean) => void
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
  /** Set for a server's disk: its name among the measured disks. */
  place?: string
}

export const AppTag = ({ app }: { app: Owned }) => <small className={app.missing ? 'app missing' : 'app'}>{app.app}{app.missing && ', may be left over'}</small>
export const Dot = ({ kind }: { kind: Kind }) => <i className={`dot ${kind}`} />
export const Key = ({ kinds = Object.keys(LABEL) as Kind[] }: { kinds?: Kind[] }) => (
  <div className="key">
    {kinds.map((k) => <span key={k}><Dot kind={k} />{k === 'other' ? 'Other files' : LABEL[k]}</span>)}
  </div>
)

export function Dialog({ title, locked, onClose, children }: { title: string; locked?: boolean; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = ref.current!
    if (!d.open) d.showModal()
  }, [])
  // The browser lets a page refuse Escape only once, so a locked dialog also stops the key itself.
  useEffect(() => {
    if (!locked) return
    const stay = (e: KeyboardEvent) => { if (e.key === 'Escape') e.preventDefault() }
    addEventListener('keydown', stay, true)
    return () => removeEventListener('keydown', stay, true)
  }, [locked])
  const closed = () => (locked ? ref.current?.showModal() : onClose())
  return <dialog ref={ref} aria-label={title} onCancel={(e) => locked && e.preventDefault()} onClose={closed}><div><h2>{title}</h2>{children}</div></dialog>
}

/** What cleaning these would free. */
export function Gains({ items, suffix }: { items: Item[]; suffix: string }) {
  const g = gains(items)
  return (
    <span>
      <span className="num">{size(g.drive || g.docker)}</span> {suffix}
      {!g.drive && g.docker > 0 && <small className="block">Inside Docker. It returns to Windows only after a compact</small>}
      {g.drive > 0 && g.docker > 0 && <small className="block">Plus {size(g.docker)} inside Docker, which returns to Windows only after a compact</small>}
    </span>
  )
}

/** A row's safety label. On narrow windows only its shape shows. */
export const Label = ({ kind }: { kind: Kind }) => {
  const text = kind === 'other' ? 'Other files' : LABEL[kind]
  return <span className="label" title={text}><Dot kind={kind} /><span>{text}</span></span>
}

/** One block for each label, with its size beside it. */
export function Split({ items }: { items: Item[] }) {
  const parts = byKind(items)
  return (
    <div>
      <div className="bar" aria-hidden="true">{parts.map((p) => <i key={p.kind} style={{ flexGrow: p.bytes, background: `var(--${p.kind})` }} />)}</div>
      <ul className="key">{parts.map((p) => <li key={p.kind}><Dot kind={p.kind} />{LABEL[p.kind]} <b>{size(p.bytes)}</b></li>)}</ul>
    </div>
  )
}

/** The top of every page: what it is, how the scan is going, and its tabs. */
export function Header<T extends string>({ title, about, status, action, extra, tabs, tab, onTab, disabled }: {
  title: string; about?: ReactNode; status?: ReactNode; action?: ReactNode; extra?: ReactNode
  tabs?: [T, string][]; tab?: T; onTab?: (t: T) => void; disabled?: boolean
}) {
  return (
    <header className="top">
      <div><h1>{title}</h1>{about && <p className="dim">{about}</p>}</div>
      <div className="top">
        <small className="dim" role="status">{status}</small>
        {extra}
        {action}
        {tabs && <div className="tabs">{tabs.map(([k, t]) => <button key={k} aria-pressed={tab === k} disabled={disabled} onClick={() => onTab?.(k)}>{t}</button>)}</div>}
      </div>
    </header>
  )
}

/** What went wrong in a run over many things. */
export function Problems({ title, list }: { title: string; list: { name: string; why: string | null }[] }) {
  if (!list.length) return null
  return (
    <>
      <b>{title}</b>
      <ul className="list" tabIndex={0}>{list.map((p, i) => <li className="row one" key={i}><div><b>{p.name}</b><span className="meta">{p.why}</span></div></li>)}</ul>
    </>
  )
}

/** How full a disk is. */
export function Full({ used, total }: { used: number; total: number }) {
  const pc = total ? Math.min(100, Math.round((100 * used) / total)) : 0
  return <span className="share"><span className="gauge"><i style={{ width: `${pc}%` }} /></span><small>{pc}%</small></span>
}
