import { invoke } from '@tauri-apps/api/core'
import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { LABEL, canAdd, size, type Item, type Outcome } from './model'
import { Dialog } from './ui'

export type Target = { path: string; name: string; bytes: number; folder: boolean; item?: Item }
export type MenuAt = { x: number; y: number; target: Target }

/** Where to open the menu. The keyboard's menu key gives no position, so use the element. */
export function menuAt(e: MouseEvent, target: Target): MenuAt {
  e.preventDefault()
  e.stopPropagation()
  if (e.clientX || e.clientY) return { x: e.clientX, y: e.clientY, target }
  const box = (e.target as Element).getBoundingClientRect()
  return { x: box.left + 12, y: box.bottom, target }
}

type Action = { label: string; run: () => void; danger?: boolean; off?: boolean } | 'line'

export function Menu({ at, actions, onClose }: { at: MenuAt; actions: Action[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [spot, setSpot] = useState({ left: at.x, top: at.y })
  useLayoutEffect(() => {
    const box = ref.current!.getBoundingClientRect()
    setSpot({
      left: Math.max(8, Math.min(at.x, innerWidth - box.width - 8)),
      top: Math.max(8, Math.min(at.y, innerHeight - box.height - 8)),
    })
  }, [at])
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null
    ref.current?.querySelector<HTMLElement>('button:not(:disabled)')?.focus()
    const away = (e: Event) => { if (!ref.current?.contains(e.target as globalThis.Node)) onClose() }
    addEventListener('pointerdown', away, true)
    addEventListener('wheel', away, true)
    addEventListener('blur', onClose)
    return () => {
      removeEventListener('pointerdown', away, true)
      removeEventListener('wheel', away, true)
      removeEventListener('blur', onClose)
      if (document.activeElement === document.body) before?.focus()
    }
  }, [onClose])
  const keys = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape' || e.key === 'Tab') onClose()
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key]
    if (!step) return
    const all = [...ref.current!.querySelectorAll<HTMLElement>('button:not(:disabled)')]
    all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus()
    e.preventDefault()
  }
  return (
    <div className="menu" ref={ref} role="menu" aria-label={at.target.name} style={spot} onKeyDown={keys} onContextMenu={(e) => e.preventDefault()}>
      <p className="menu-title">{at.target.name}<span className="dim">{size(at.target.bytes)}</span></p>
      {actions.map((a, i) => a === 'line'
        ? <hr key={i} />
        : <button key={a.label} role="menuitem" disabled={a.off} className={a.danger ? 'danger' : ''} onClick={() => { onClose(); a.run() }}>{a.label}</button>)}
    </div>
  )
}

/** Confirms removing one file or folder that the user picked, then does it. */
export function Remove({ target, forGood, onClose }: { target: Target; forGood: boolean; onClose: (removed: boolean) => void }) {
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const [blocked, setBlocked] = useState<string | null>(null)
  const [result, setResult] = useState<Outcome | null>(null)
  useEffect(() => {
    invoke('can_remove', { path: target.path }).catch((e) => setBlocked(String(e)))
  }, [target.path])
  const go = async () => {
    setBusy(true)
    try {
      const o = await invoke<Outcome>('remove', { path: target.path, forGood })
      if (o.status === 'cleaned') return onClose(true)
      setResult(o)
    } catch (e) {
      setBlocked(String(e))
    }
    setBusy(false)
  }
  const what = target.folder ? 'folder and everything in it' : 'file'
  if (blocked || result) {
    return (
      <Dialog title={result?.status === 'partly' ? `Only part of ${target.name} was removed` : `${target.name} wasn’t removed`} onClose={() => onClose(result?.status === 'partly')}>
        <p>{blocked ?? result?.reason}</p>
        <div className="act"><button className="go" onClick={() => onClose(result?.status === 'partly')}>Close</button></div>
      </Dialog>
    )
  }
  return (
    <Dialog title={forGood ? `Delete ${target.name} for good?` : `Move ${target.name} to the Recycle Bin?`} locked={busy} onClose={() => onClose(false)}>
      <p><b>{size(target.bytes)}</b> {target.folder ? 'folder' : 'file'}{target.item && `. ${LABEL[target.item.safety]}: ${target.item.note}`}</p>
      <code>{target.path}</code>
      {forGood
        ? <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />I don’t need this {what}, and I know it can’t be restored</label>
        : <p className="note">You can restore it from the Recycle Bin. The space isn’t free until the bin is emptied.</p>}
      <div className="act">
        <button className="plain" disabled={busy} onClick={() => onClose(false)}>Cancel</button>
        <button className="go" disabled={busy || (forGood && !sure)} onClick={go}>{busy ? 'Removing…' : forGood ? 'Delete for good' : 'Move to Recycle Bin'}</button>
      </div>
    </Dialog>
  )
}

type Doing = {
  busy: boolean; inBasket: boolean
  reveal: (p: string) => void; open: (p: string) => void; copy: (p: string) => void
  toggle: (i: Item) => void; clean: (i: Item) => void; emptyBin: () => void
  remove: (t: Target, forGood: boolean) => void
}
/** What the menu offers for a file or folder. */
export function actionsFor(t: Target, d: Doing): Action[] {
  const bin = t.path.slice(2).toLowerCase().startsWith('\\$recycle.bin')
  const { item } = t
  return [
    ...(t.folder && !bin ? [{ label: 'Open in Explorer', run: () => d.open(t.path) }] : []),
    ...(!bin ? [{ label: t.folder ? 'Show in parent folder' : 'Show in Explorer', run: () => d.reveal(t.path) }] : []),
    { label: 'Copy path', run: () => d.copy(t.path) },
    ...(item && canAdd(item)
      ? ['line' as const,
          { label: d.inBasket ? 'Remove from basket' : 'Add to basket', run: () => d.toggle(item) },
          { label: 'Clean now…', run: () => d.clean(item), off: d.busy }]
      : []),
    'line',
    ...(bin
      ? [{ label: 'Empty Recycle Bin…', run: d.emptyBin, danger: true, off: d.busy }]
      : [{ label: 'Move to Recycle Bin…', run: () => d.remove(t, false), off: d.busy },
         { label: 'Delete for good…', run: () => d.remove(t, true), danger: true, off: d.busy }]),
  ]
}
