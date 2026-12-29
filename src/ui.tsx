import { useEffect, useRef, type MouseEvent, type ReactNode } from 'react'
import type { Target } from './Menu'
import { LABEL, type Item, type Kind, type Safety } from './model'

/** What every view needs to add items to the basket and show them in Explorer. */
export type Ctx = { basket: ReadonlySet<string>; toggleItems: (i: Item[]) => void; reveal: (path: string) => void; menu: (e: MouseEvent, t: Target) => void }

export const Dot = ({ kind }: { kind: Kind }) => <i className={`dot ${kind}`} />
export const Key = ({ other }: { other?: boolean }) => (
  <div className="key">
    {other && <span><Dot kind="other" />Other files</span>}
    {(Object.keys(LABEL) as Safety[]).map((s) => <span key={s}><Dot kind={s} />{LABEL[s]}</span>)}
  </div>
)

export function Dialog({ title, locked, onClose, children }: { title: string; locked?: boolean; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = ref.current!
    if (!d.open) d.showModal()
  }, [])
  return <dialog ref={ref} aria-label={title} onCancel={(e) => locked && e.preventDefault()} onClose={onClose}><div><h2>{title}</h2>{children}</div></dialog>
}
