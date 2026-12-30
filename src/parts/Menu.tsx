import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { canAdd, size, type Drive, type Item, type Owned } from '../model'

export type Target = {
  path: string
  name: string
  bytes: number
  folder: boolean
  item?: Item
  /** A repository that can go, and everything the user was told is only here. */
  repo?: string[]
  /** What would be lost with it. */
  risks?: string[]
}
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

type Doing = {
  busy: boolean; isSelected: boolean
  /** The kind of drive: only fixed ones have a Recycle Bin, and network ones can only be looked at. */
  kind: Drive['kind']
  reveal: (p: string) => void; open: (p: string) => void; copy: (p: string) => void
  owner?: Owned; uninstall: (o: Owned) => void
  toggle: (i: Item) => void; clean: (i: Item) => void; emptyBin: () => void
  remove: (t: Target, forGood: boolean) => void
  /** Adds a folder to the ones that count as build output. */
  treat: (t: Target) => void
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
          { label: d.isSelected ? 'Unselect' : 'Select for cleaning', run: () => d.toggle(item) },
          { label: 'Clean now…', run: () => d.clean(item), off: d.busy }]
      : []),
    ...(t.folder && !bin && !item && d.kind !== 'network' ? ['line' as const, { label: 'Treat as build folder…', run: () => d.treat(t) }] : []),
    ...(d.owner?.id ? ['line' as const, { label: `Uninstall ${d.owner.app}…`, run: () => d.uninstall(d.owner!), off: d.busy }] : []),
    ...(d.kind === 'network' ? [] : ['line' as const]),
    ...(d.kind === 'network' ? [] : bin
      ? [{ label: 'Empty Recycle Bin…', run: d.emptyBin, danger: true, off: d.busy }]
      : [...(d.kind === 'fixed' ? [{ label: 'Move to Recycle Bin…', run: () => d.remove(t, false), off: d.busy }] : []),
         { label: 'Delete for good…', run: () => d.remove(t, true), danger: true, off: d.busy }]),
  ]
}
