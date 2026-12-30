import { Channel, invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState, type MouseEvent } from 'react'
import { ago, owners, parentOf, size, type Device, type Disk, type Entry, type Item, type Look } from './model'
import { DriveView } from './DriveView'
import { Menu, menuAt, type MenuAt } from './Menu'
import { Dialog, Key, ListRow, type Ctx } from './ui'

type Tab = 'overview' | 'folders' | 'files'
const TABS: [Tab, string][] = [['overview', 'Overview'], ['folders', 'Folders'], ['files', 'Biggest files']]
/** A disk that was measured, or is being measured. */
type Measured = { version: number; items: Item[]; state: 'reading' | 'done' | 'stopped' | 'failed'; files: number; bytes: number }
const NO_APPS = owners([])
const NONE: ReadonlySet<string> = new Set()

/** One server. Everything here only looks. */
export function NetworkView({ device, ctx, onRemoved }: { device: Device; ctx: Ctx; onRemoved: () => void }) {
  const [look, setLook] = useState<Look | null>(null)
  const [error, setError] = useState('')
  const [tab, setTab] = useState<Tab>('overview')
  const [at, setAt] = useState('')
  const [start, setStart] = useState<string>()
  const [disks, setDisks] = useState<Record<string, Measured>>({})
  const [removing, setRemoving] = useState(false)
  const [menu, setMenu] = useState<MenuAt | null>(null)
  const [said, setSaid] = useState('')
  const live = useRef(true)

  const measure = useCallback(async (disk: string) => {
    const set = (m: Partial<Measured>) => live.current && setDisks((d) => ({ ...d, [disk]: { ...d[disk], ...m } }))
    // Only one disk is read at a time, so this stops any other.
    setDisks((d) => Object.fromEntries(Object.entries(d).map(([k, m]) => [k, m.state === 'reading' ? { ...m, state: 'stopped' } : m])))
    set({ version: 0, items: [], state: 'reading', files: 0, bytes: 0 })
    setError('')
    const channel = new Channel<{ files: number; bytes: number }>()
    channel.onmessage = (w) => set({ ...w, version: Date.now() })
    try {
      const done = await invoke<boolean>('scan_device', { id: device.id, disk, channel })
      const items = await invoke<Item[]>('device_items', { id: device.id, disk })
      set({ items, state: done ? 'done' : 'stopped', ...(done && { version: Date.now() }) })
    } catch (e) {
      set({ state: 'failed' })
      if (live.current) setError(String(e))
    }
  }, [device.id])

  const open = useCallback(async () => {
    setError('')
    setLook(null)
    setDisks({})
    try {
      const found = await invoke<Look>('open_device', { id: device.id })
      if (!live.current) return
      setLook(found)
      setAt(found.disks[0].path)
      void measure(found.disks[0].path)
    } catch (e) {
      if (live.current) setError(String(e))
    }
  }, [device.id, measure])
  useEffect(() => {
    live.current = true
    void open()
    return () => {
      live.current = false
      void invoke('cancel_device')
    }
  }, [open])

  const disk = look?.disks.find((d) => d.path === at)
  const now = disks[at]
  const reading = Object.entries(disks).find(([, m]) => m.state === 'reading')
  const copy = (path: string) => {
    navigator.clipboard.writeText(path).then(() => setSaid(`Copied ${path}`), () => setSaid('Couldn’t copy the path'))
  }
  const show = (path: string | null, on = at) => {
    setAt(on)
    setStart(path ?? undefined)
    setTab('folders')
  }
  const place = `${device.id}|${at}`
  const mine: Ctx = {
    ...ctx, apps: NO_APPS, selected: NONE, place, reveal: copy,
    menu: (e: MouseEvent, t) => setMenu(menuAt(e, t)),
  }
  const closeMenu = useCallback(() => setMenu(null), [])
  return (
    <>
      <main>
        <div className="top">
          <div>
            <h1>{device.name}</h1>
            <p className="dim">{look ? `${look.system} · ${device.user} at ${device.host}` : error ? 'Not connected' : `Connecting to ${device.host}…`}</p>
          </div>
          <div className="top">
            <small className="dim" role="status">{reading ? `Reading ${reading[0]}${reading[1].files ? `, ${reading[1].files.toLocaleString()} files` : ''}` : said}</small>
            {reading ? <button onClick={() => invoke('cancel_device')}>Stop</button> : <button disabled={!look && !error} onClick={() => (look && at ? measure(at) : open())}>{look ? 'Scan again' : 'Try again'}</button>}
            <div className="tabs">
              {TABS.map(([k, t]) => <button key={k} aria-pressed={tab === k} disabled={!look} onClick={() => { setStart(undefined); setTab(k) }}>{t}</button>)}
            </div>
          </div>
        </div>
        {error && <p className="note" role="alert">{error}</p>}
        {look && tab === 'overview' && <Overview look={look} user={device.user} disks={disks} measure={(d) => { setAt(d); void measure(d) }} show={show} />}
        {look && disk && tab !== 'overview' && (
          <>
            {look.disks.length > 1 && (
              <div className="tabs disks" role="group" aria-label="Disk">
                {look.disks.map((d) => <button key={d.path} aria-pressed={d.path === at} onClick={() => { setStart(undefined); setAt(d.path) }}>{d.path} <small className="dim">{size(d.used)}</small></button>)}
              </div>
            )}
            {now?.state === 'reading' && <progress aria-label={`Reading ${at}`} max={disk.used} value={now.bytes || undefined} />}
            {now?.state === 'stopped' && <p className="note">You stopped this scan, so some folders are missing.</p>}
            {!now?.version
              ? now?.state === 'reading'
                ? <p className="dim">Reading {at}…</p>
                : <p className="note">{at} hasn’t been measured. <button onClick={() => measure(at)}>Measure it</button></p>
              : tab === 'folders'
                ? <DriveView key={`${place}|${start}`} root={at} start={start} version={now.version} partial={now.state !== 'done'} used={disk.used} items={now.items} {...mine} />
                : <Files place={place} version={now.version} copy={copy} onMenu={mine.menu} />}
          </>
        )}
      </main>
      <footer>
        <span>View only. Apart from its own key, Moult changes nothing on this server.</span>
        <button onClick={() => setRemoving(true)}>Remove from Moult…</button>
      </footer>
      {menu && <Menu at={menu} onClose={closeMenu} actions={[{ label: 'Copy path', run: () => copy(menu.target.path) }]} />}
      {removing && <RemoveDevice device={device} onClose={(gone) => { setRemoving(false); if (gone) onRemoved() }} />}
    </>
  )
}

function Overview({ look, user, disks, measure, show }: {
  look: Look; user: string; disks: Record<string, Measured>
  measure: (disk: string) => void; show: (path: string | null, disk?: string) => void
}) {
  const found = Object.entries(disks).flatMap(([disk, m]) => m.items.map((item) => ({ item, disk })))
  const all = [...look.docker.map((item) => ({ item, disk: '' })), ...found].sort((a, b) => b.item.bytes - a.item.bytes)
  const can = all.filter(({ item }) => item.safety !== 'keep')
  const keep = all.filter(({ item }) => item.safety === 'keep')
  const row = ({ item: i, disk }: { item: Item; disk: string }) => (
    <ListRow key={i.id} name={i.name} kind={i.safety} bytes={i.bytes} facts={[i.path ? null : i.group, i.note, i.path]}
      action={i.path && <button aria-label={`Show ${i.name} in Folders`} onClick={() => show(i.path, disk)}>Show</button>} />
  )
  const reading = Object.values(disks).some((m) => m.state === 'reading')
  return (
    <div>
      <h2>Disks</h2>
      {look.disks.map((d) => <DiskRow key={d.path} disk={d} state={disks[d.path]?.state} measure={() => measure(d.path)} show={() => show(null, d.path)} />)}
      {look.network.length > 0 && <p className="dim">Not measured, because they’re on another server: {look.network.join(', ')}</p>}
      {!look.admin && <p className="note group">{user} isn’t an administrator here, so folders it can’t open are missing from the sizes.</p>}
      <section className="group">
        <header><h2>Worth a look</h2><Key kinds={['rebuild', 'download', 'data', 'keep']} /></header>
        {can.map(row)}
        {!can.length && <p className="note">{reading ? 'Looking for caches and logs…' : 'No known caches or logs on the disks measured so far. Folders shows everything else.'}</p>}
      </section>
      {keep.length > 0 && <section className="group"><header><h2>Leave alone</h2></header>{keep.map(row)}</section>}
    </div>
  )
}

function DiskRow({ disk: d, state, measure, show }: { disk: Disk; state?: Measured['state']; measure: () => void; show: () => void }) {
  return (
    <div className="row disk">
      <div>
        <b>{d.path}</b>
        <span className="gauge"><i style={{ width: `${d.total ? Math.min(100, (100 * d.used) / d.total) : 0}%` }} /></span>
        <span className="meta">{size(d.free)} free of {size(d.total)}</span>
      </div>
      <span className="num">{size(d.used)}</span>
      {state === 'reading' ? <button disabled>Reading…</button> : state === 'done' || state === 'stopped' ? <button onClick={show}>Folders</button> : <button onClick={measure}>Measure</button>}
    </div>
  )
}

function Files({ place, version, copy, onMenu }: { place: string; version: number; copy: (p: string) => void; onMenu: Ctx['menu'] }) {
  const [files, setFiles] = useState<Entry[] | null>(null)
  const [query, setQuery] = useState('')
  useEffect(() => {
    let live = true
    void invoke<Entry[]>('biggest_files', { drive: place }).then((l) => live && setFiles(l))
    return () => void (live = false)
  }, [place, version])
  if (!files) return <p className="note">Reading files…</p>
  const q = query.trim().toLowerCase()
  const shown = files.filter((f) => f.path.toLowerCase().includes(q))
  return (
    <div>
      <div className="top">
        <h2>The {files.length} biggest files, {size(files.reduce((n, f) => n + f.bytes, 0))}</h2>
        <input type="search" aria-label="Search files" placeholder="Search names or folders" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      {shown.map((f) => (
        <ListRow key={f.path} name={f.name} kind="other" bytes={f.bytes} facts={[parentOf(f.path), f.modified > 0 && `changed ${ago(f.modified)}`]}
          action={<button aria-label={`Copy the path of ${f.name}`} onClick={() => copy(f.path)}>Copy path</button>}
          onMenu={(e) => onMenu(e, { path: f.path, name: f.name, bytes: f.bytes, folder: false })} />
      ))}
      {!shown.length && <p className="note group">{files.length ? 'No files match. Clear the search.' : 'No large files here.'}</p>}
    </div>
  )
}

function RemoveDevice({ device, onClose }: { device: Device; onClose: (gone: boolean) => void }) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const go = async (hereOnly: boolean) => {
    setBusy(true)
    try {
      await invoke('remove_device', { id: device.id, hereOnly })
      return onClose(true)
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  return (
    <Dialog title={`Remove ${device.name} from Moult?`} locked={busy} onClose={() => onClose(false)}>
      <p>Moult takes its key off the server and forgets it. Nothing else there changes.</p>
      {error && (
        <div className="note warn" role="alert">
          <p>{error}</p>
          <p>You can still remove it here. Moult’s key then stays on the server: delete the line ending in <b>moult-{device.id}</b> from {device.user}’s ~/.ssh/authorized_keys.</p>
        </div>
      )}
      <div className="act">
        <button className="plain" disabled={busy} onClick={() => onClose(false)}>Cancel</button>
        {error && <button disabled={busy} onClick={() => go(true)}>Remove only here</button>}
        <button className="go" disabled={busy} onClick={() => go(false)}>{busy ? 'Removing…' : error ? 'Try again' : 'Remove'}</button>
      </div>
    </Dialog>
  )
}
