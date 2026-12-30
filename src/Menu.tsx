import { invoke } from '@tauri-apps/api/core'
import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from 'react'
import { LABEL, canAdd, size, type Drive, type Item, type Outcome, type Owned } from './model'
import { Dialog, Dot } from './ui'

export type Target = {
  path: string
  name: string
  bytes: number
  folder: boolean
  item?: Item
  /** A repository, and what the user was told isn’t on its remote. */
  repo?: string[]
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
  busy: boolean; isSelected: boolean
  /** The kind of drive: only fixed ones have a Recycle Bin, and network ones can only be looked at. */
  kind: Drive['kind']
  reveal: (p: string) => void; open: (p: string) => void; copy: (p: string) => void
  owner?: Owned; uninstall: (o: Owned) => void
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
          { label: d.isSelected ? 'Unselect' : 'Select for cleaning', run: () => d.toggle(item) },
          { label: 'Clean now…', run: () => d.clean(item), off: d.busy }]
      : []),
    ...(d.owner?.id ? ['line' as const, { label: `Uninstall ${d.owner.app}…`, run: () => d.uninstall(d.owner!), off: d.busy }] : []),
    ...(d.kind === 'network' ? [] : ['line' as const]),
    ...(d.kind === 'network' ? [] : bin
      ? [{ label: 'Empty Recycle Bin…', run: d.emptyBin, danger: true, off: d.busy }]
      : [...(d.kind === 'fixed' ? [{ label: 'Move to Recycle Bin…', run: () => d.remove(t, false), off: d.busy }] : []),
         { label: 'Delete for good…', run: () => d.remove(t, true), danger: true, off: d.busy }]),
  ]
}

/** Shows everything an app keeps on the drive, then opens its own uninstaller. */
export function Uninstall({ app, folders, onClose }: { app: Owned; folders: Owned[]; onClose: (scan: boolean) => void }) {
  const [sizes, setSizes] = useState<number[]>([])
  const [state, setState] = useState<'ask' | 'uninstaller' | 'settings' | 'refused'>('ask')
  const [error, setError] = useState('')
  useEffect(() => {
    invoke<number[]>('sizes', { paths: folders.map((f) => f.path) }).then(setSizes, (e) => setError(String(e)))
  }, [folders])
  const rows = folders.map((f, i) => ({ ...f, bytes: sizes[i] ?? 0 })).sort((a, b) => b.bytes - a.bytes)
  const go = () => invoke<typeof state>('uninstall', { id: app.id }).then(setState, (e) => setError(String(e)))
  const settings = () => invoke('open_apps_settings').then(() => setState('settings'), (e) => setError(String(e)))
  if (state === 'uninstaller' || state === 'settings') {
    return (
      <Dialog title={state === 'settings' ? `Find ${app.app} in Windows Settings` : `Finish in ${app.app}’s uninstaller`} onClose={() => onClose(false)}>
        <p>{state === 'settings' ? 'The list of installed apps is open. Uninstall it there.' : 'It has opened in its own window.'} When it’s done, scan again to see what is left. Any folders it leaves behind can be deleted with a right-click.</p>
        <div className="act">
          <button className="plain" onClick={() => onClose(false)}>Close</button>
          <button className="go" onClick={() => onClose(true)}>Scan again</button>
        </div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Uninstall ${app.app}?`} onClose={() => onClose(false)}>
      <p><b>{size(rows.reduce((n, r) => n + r.bytes, 0))}</b> in {rows.length} folder{rows.length === 1 ? '' : 's'}</p>
      <div className="list" tabIndex={0}>
        {rows.map((r) => (
          <div className="row two" key={r.path}>
            <div><b>{r.program ? 'The app' : 'Its data'}</b><br /><code>{r.path}</code></div>
            <span className="num">{size(r.bytes)}</span>
          </div>
        ))}
      </div>
      {app.app === 'Docker Desktop' && <p className="note warn">Uninstalling Docker Desktop also deletes every image, container and volume, including databases.</p>}
      <p className="note">This opens the app’s own uninstaller. Many leave their data behind, and some delete it, so save anything you need first.</p>
      {state === 'refused' && <p role="alert">Windows didn’t get permission, so nothing was uninstalled.</p>}
      {error && <p role="alert">{error}</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        {error && <button onClick={settings}>Open Windows Settings</button>}
        <button className="go" onClick={go}>Open uninstaller</button>
      </div>
    </Dialog>
  )
}

/** Confirms removing several files, then removes them one by one. */
export function RemoveMany({ targets, forGood, onClose }: { targets: Target[]; forGood: boolean; onClose: (removed: string[]) => void }) {
  const [sure, setSure] = useState(false)
  const [step, setStep] = useState<'ask' | 'busy' | 'done'>('ask')
  const [gone, setGone] = useState<Target[]>([])
  const [failed, setFailed] = useState<{ target: Target; why: string }[]>([])
  const stop = useRef(false)
  const go = async () => {
    setStep('busy')
    for (const target of targets) {
      if (stop.current) break
      try {
        const o = await invoke<Outcome>(target.repo ? 'remove_repo' : 'remove', { path: target.path, forGood, seen: target.repo })
        if (o.status === 'cleaned') setGone((g) => [...g, target])
        else setFailed((f) => [...f, { target, why: o.reason ?? 'It wasn’t removed' }])
      } catch (e) {
        setFailed((f) => [...f, { target, why: String(e) }])
      }
    }
    setStep('done')
  }
  const sum = (list: Target[]) => size(list.reduce((n, t) => n + t.bytes, 0))
  const [one, more] = targets.some((t) => t.repo) ? ['repository', 'repositories'] : ['file', 'files']
  const count = (n: number) => `${n} ${n === 1 ? one : more}`
  const close = () => onClose(gone.map((t) => t.path))
  if (step !== 'ask') {
    const busy = step === 'busy'
    const done = gone.length + failed.length
    return (
      <Dialog title={busy ? 'Removing…' : `${forGood ? 'Deleted' : 'Recycled'} ${count(gone.length)}, ${sum(gone)}`} locked={busy} onClose={close}>
        {busy && <progress max={targets.length} value={done} aria-label="Finished" />}
        <p role="status">{done} of {targets.length} finished{!busy && done < targets.length && '. You stopped before the rest'}</p>
        {!busy && !forGood && gone.length > 0 && <p className="note">The space isn’t free until the Recycle Bin is emptied.</p>}
        {failed.length > 0 && (
          <>
            <b>Not removed</b>
            <div className="list" tabIndex={0}>{failed.map((f) => <div className="row one" key={f.target.path}><div><b>{f.target.name}</b><span className="meta">{f.why}</span></div></div>)}</div>
          </>
        )}
        <div className="act">{busy ? <button onClick={() => (stop.current = true)}>Stop</button> : <button className="go" onClick={close}>Close</button>}</div>
      </Dialog>
    )
  }
  return (
    <Dialog title={forGood ? `Delete ${count(targets.length)} for good?` : `Move ${count(targets.length)} to the Recycle Bin?`} onClose={() => onClose([])}>
      <p><b>{sum(targets)}</b> in total</p>
      <div className="list" tabIndex={0}>
        {targets.map((t) => <div className="row two" key={t.path}><div><b>{t.name}</b>{t.repo && t.repo.length > 0 && <span className="meta"><Dot kind="data" />Lost for good: {t.repo.join(', ')}</span>}<br /><code>{t.path}</code></div><span className="num">{size(t.bytes)}</span></div>)}
      </div>
      {forGood
        ? <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />I’ve checked this list, and I know these can’t be restored</label>
        : <p className="note">You can restore them from the Recycle Bin. The space isn’t free until the bin is emptied. Windows may ask about files too big for the bin.</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose([])}>Cancel</button>
        <button className="go" disabled={forGood && !sure} onClick={go}>{forGood ? 'Delete for good' : 'Move to Recycle Bin'}</button>
      </div>
    </Dialog>
  )
}
