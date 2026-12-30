import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useCallback, useEffect, useRef, useState, type MouseEvent } from 'react'
import { ago, canAdd, careful, owners, parentOf, size, total, type Device, type Disk, type Entry, type Item, type Look } from '../model'
import { AllowCleaning, CleanServer, type Pick } from '../dialogs/CleanServer'
import { FoldersPage } from './Folders'
import { Menu, menuAt, type MenuAt, type Target } from '../parts/Menu'
import { Named, Table, actionColumn, labelColumn, sizeColumn, type Column } from '../parts/Table'
import { Dialog, Full, Header, type Ctx } from '../parts/ui'

type Tab = 'overview' | 'folders' | 'files'
const TABS: [Tab, string][] = [['overview', 'Overview'], ['folders', 'Folders'], ['files', 'Biggest files']]
/** A disk that was measured, or is being measured. */
type Measured = { version: number; items: Item[]; state: 'reading' | 'done' | 'stopped' | 'failed'; files: number; bytes: number }
const NO_APPS = owners([])
const NONE: ReadonlySet<string> = new Set()
const toPick = (i: Item): Pick => (i.path ? { kind: 'cache', path: i.path, name: i.name, bytes: i.bytes } : { kind: 'docker', name: i.name, bytes: i.bytes })

/** One server. It can only be looked at until the user allows cleaning there. */
export function ServerPage({ device, ctx, onRemoved, onChanged }: { device: Device; ctx: Ctx; onRemoved: () => void; onChanged: (d: Device) => void }) {
  const [look, setLook] = useState<Look | null>(null)
  const [error, setError] = useState('')
  const [tab, setTab] = useState<Tab>('overview')
  const [at, setAt] = useState('')
  const [start, setStart] = useState<string>()
  const [disks, setDisks] = useState<Record<string, Measured>>({})
  const [removing, setRemoving] = useState(false)
  const [allowing, setAllowing] = useState(false)
  /** IDs of ticked caches, and ticked files by path. */
  const [ticked, setTicked] = useState<ReadonlySet<string>>(NONE)
  const [files, setFiles] = useState<ReadonlyMap<string, Pick>>(new Map())
  const [deleting, setDeleting] = useState<Pick[] | null>(null)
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
    setTicked(NONE)
    setFiles(new Map())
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
  const go = (disk: string) => {
    // What is ticked on another disk would be out of sight.
    if (disk !== at) setFiles(new Map())
    setAt(disk)
  }
  const show = (path: string | null, on = at) => {
    go(on)
    setStart(path ?? undefined)
    setTab('folders')
  }
  const place = `${device.id}|${at}`
  const cleaning = device.cleaning && !!look && !look.viewOnly
  // System caches need the administrator, whatever Moult is allowed.
  const offered = (i: Item) => cleaning && canAdd(i) && (look.admin || i.group !== 'System')
  const items = (list: Item[]) => list.map((i) => (offered(i) ? i : { ...i, clean: 'no' as const }))
  const every = look ? [...look.docker, ...Object.values(disks).flatMap((d) => d.items)] : []
  const chosen = every.filter((i) => ticked.has(i.id) && offered(i))
  const setItems = (list: Item[], on: boolean) => setTicked((old) => {
    const next = new Set(old)
    for (const i of list) on ? next.add(i.id) : next.delete(i.id)
    return next
  })
  const picks = tab === 'files' ? [...files.values()] : chosen.map(toPick)
  const bytes = tab === 'files' ? picks.reduce((n, p) => n + p.bytes, 0) : total(chosen)
  const clear = () => (tab === 'files' ? setFiles(new Map()) : setTicked(NONE))
  const remove = (t: Target) => setDeleting([{ kind: 'path', path: t.path, name: t.name, bytes: t.bytes }])
  const finished = (gone: Set<string>) => {
    if (!gone.size) return
    const at = Date.now()
    const left = (i: Item) => !gone.has(i.path ?? i.name) && ![...gone].some((g) => i.path?.startsWith(`${g}/`))
    setTicked(NONE)
    setFiles(new Map())
    setLook((l) => l && { ...l, docker: l.docker.filter(left) })
    setDisks((d) => Object.fromEntries(Object.entries(d).map(([k, m]) => [k, { ...m, items: m.items.filter(left), version: m.version && at }])))
  }
  const mine: Ctx = {
    ...ctx, apps: NO_APPS, selected: ticked, place, reveal: copy, setItems,
    toggleItems: (l) => setItems(l, !l.every((i) => ticked.has(i.id))),
    menu: (e: MouseEvent, t) => setMenu(menuAt(e, t)),
  }
  const closeMenu = useCallback(() => setMenu(null), [])
  return (
    <>
      <main>
        <Header title={device.name} tabs={TABS} tab={tab} disabled={!look} onTab={(t) => { setStart(undefined); setTab(t) }}
          about={look ? `${look.system} · ${device.user} at ${device.host}` : error ? 'Not connected' : `Connecting to ${device.host}…`}
          status={reading ? `Reading ${reading[0]}${reading[1].files ? `, ${reading[1].files.toLocaleString()} files` : ''}` : said}
          action={reading
            ? <button onClick={() => invoke('cancel_device')}>Stop</button>
            : <button disabled={!look && !error} onClick={() => (look && at ? measure(at) : open())}>{look ? 'Scan again' : 'Try again'}</button>} />
        {error && <p className="note" role="alert">{error}</p>}
        {look && tab === 'overview' && <Overview look={look} user={device.user} disks={disks} ticked={ticked} setItems={cleaning ? setItems : undefined} offered={offered} measure={(d) => { go(d); void measure(d) }} show={show} />}
        {look && disk && tab !== 'overview' && (
          <>
            {look.disks.length > 1 && (
              <div className="tabs disks" role="group" aria-label="Disk">
                {look.disks.map((d) => <button key={d.path} aria-pressed={d.path === at} onClick={() => { setStart(undefined); go(d.path) }}>{d.path} <small className="dim">{size(d.used)}</small></button>)}
              </div>
            )}
            {now?.state === 'reading' && <progress aria-label={`Reading ${at}`} max={disk.used} value={now.bytes || undefined} />}
            {now?.state === 'stopped' && <p className="note">You stopped this scan, so some folders are missing.</p>}
            {!now?.version
              ? now?.state === 'reading'
                ? <p className="dim">Reading {at}…</p>
                : <p className="note">{at} hasn’t been measured. <button onClick={() => measure(at)}>Measure it</button></p>
              : tab === 'folders'
                ? <FoldersPage key={`${place}|${start}`} root={at} start={start} version={now.version} partial={now.state !== 'done'} used={disk.used} items={items(now.items)} {...mine} />
                : <Files place={place} version={now.version} copy={copy} onMenu={mine.menu} picked={files} setPicked={cleaning ? setFiles : undefined} />}
          </>
        )}
      </main>
      <footer>
        {picks.length > 0
          ? <span><span className="num">{size(bytes)}</span> selected on {device.name}</span>
          : <span>{cleaning ? 'Cleaning is on. Tick caches or files, or right-click a folder.' : look?.viewOnly ? `View only. ${look.viewOnly}.` : 'View only. Apart from its own key, Moult changes nothing on this server.'}</span>}
        {picks.length > 0
          ? <div className="act"><button className="plain" onClick={clear}>Clear</button><button className="go" disabled={!!reading} title={reading ? 'Wait for the scan to finish, or stop it' : undefined} onClick={() => setDeleting(picks)}>Review and delete…</button></div>
          : <div className="act">
            {device.cleaning
              ? <button onClick={() => void invoke<Device>('allow_cleaning', { id: device.id, on: false }).then((d) => { setTicked(NONE); setFiles(new Map()); onChanged(d) }, (e) => setError(String(e)))}>Turn cleaning off</button>
              : look && !look.viewOnly && <button onClick={() => setAllowing(true)}>Allow cleaning…</button>}
            <button onClick={() => setRemoving(true)}>Remove from Moult…</button>
          </div>}
      </footer>
      {menu && <Menu at={menu} onClose={closeMenu} actions={[
        { label: 'Copy path', run: () => copy(menu.target.path) },
        ...(cleaning ? ['line' as const, { label: 'Delete for good…', run: () => remove(menu.target), danger: true, off: !!reading }] : []),
      ]} />}
      {allowing && <AllowCleaning device={device} onClose={(d) => { setAllowing(false); if (d) onChanged(d) }} />}
      {deleting && <CleanServer device={device} picks={deleting} onClose={(done) => { setDeleting(null); finished(new Set(done.filter((o) => o.status === 'cleaned').map((o) => o.id))) }} />}
      {removing && <RemoveDevice device={device} onClose={(gone) => { setRemoving(false); if (gone) onRemoved() }} />}
    </>
  )
}

function Overview({ look, user, disks, ticked, setItems, offered, measure, show }: {
  look: Look; user: string; disks: Record<string, Measured>
  ticked: ReadonlySet<string>; offered: (i: Item) => boolean
  /** Set only where cleaning is allowed. */
  setItems?: (i: Item[], on: boolean) => void
  measure: (disk: string) => void; show: (path: string | null, disk?: string) => void
}) {
  const found = Object.entries(disks).flatMap(([disk, m]) => m.items.map((item) => ({ item, disk })))
  const all = [...look.docker.map((item) => ({ item, disk: '' })), ...found].sort((a, b) => b.item.bytes - a.item.bytes)
  const can = all.filter(({ item }) => item.safety !== 'keep')
  const keep = all.filter(({ item }) => item.safety === 'keep')
  type Row = (typeof all)[number]
  const columns: Column<Row>[] = [
    { title: 'Name', sort: ({ item: i }) => i.name.toLowerCase(), cell: ({ item: i }) => <Named name={i.name} notes={[i.path ? null : i.group, i.note]} path={i.path} /> },
    labelColumn(({ item }) => item.safety),
    sizeColumn(({ item }) => item.bytes),
    actionColumn(({ item: i, disk }) => i.path && <button aria-label={`Show ${i.name} in Folders`} onClick={() => show(i.path, disk)}>Show</button>),
  ]
  const why = (i: Item) => (offered(i) ? undefined : i.safety === 'keep' ? 'The server needs this' : canAdd(i) ? 'This needs an administrator account' : i.path ? 'Look inside in Folders, and delete only what you don’t need' : 'It may hold something you need, so Moult leaves it to you')
  const check = setItems && {
    name: ({ item }: Row) => item.name, on: ({ item }: Row) => ticked.has(item.id), locked: ({ item }: Row) => why(item),
    set: (rows: Row[], on: boolean) => setItems(rows.map((r) => r.item), on),
  }
  const table = (label: string, rows: Row[]) => <Table label={label} rows={rows} id={({ item }) => item.id} columns={columns} check={check} />
  const reading = Object.values(disks).some((m) => m.state === 'reading')
  return (
    <div>
      <h2>Disks</h2>
      <Table label="Disks" rows={look.disks} id={(d) => d.path} columns={[
        { title: 'Disk', cell: (d) => <span className="name">{d.path}</span>, sort: (d) => d.path },
        { title: 'Full', width: 220, sort: (d) => d.used / d.total, cell: (d) => <Full used={d.used} total={d.total} /> },
        { ...sizeColumn<Disk>((d) => d.used), title: 'Used' },
        { ...sizeColumn<Disk>((d) => d.free), title: 'Free' },
        actionColumn<Disk>((d) => {
          const state = disks[d.path]?.state
          return state === 'reading' ? <button disabled>Reading…</button>
            : state === 'done' || state === 'stopped' ? <button onClick={() => show(null, d.path)}>Folders</button>
              : <button onClick={() => measure(d.path)}>Measure</button>
        }, 116),
      ]} />
      {look.network.length > 0 && <p className="dim">Not measured, because they’re on another server: {look.network.join(', ')}</p>}
      {!look.admin && <p className="note group">{user} isn’t an administrator here, so folders it can’t open are missing from the sizes.</p>}
      <section className="group">
        <header><h2>Worth a look</h2></header>
        {can.length > 0 && table('Worth a look', can)}
        {!can.length && <p className="note">{reading ? 'Looking for caches and logs…' : 'No known caches or logs on the disks measured so far. Folders shows everything else.'}</p>}
      </section>
      {keep.length > 0 && <section className="group"><header><h2>Leave alone</h2></header>{table('Leave alone', keep)}</section>}
    </div>
  )
}

function Files({ place, version, copy, onMenu, picked, setPicked }: {
  place: string; version: number; copy: (p: string) => void; onMenu: Ctx['menu']
  picked: ReadonlyMap<string, Pick>
  /** Set only where cleaning is allowed. */
  setPicked?: (p: ReadonlyMap<string, Pick>) => void
}) {
  const [files, setFiles] = useState<Entry[] | null>(null)
  const [blocked, setBlocked] = useState<Record<string, string>>({})
  const [query, setQuery] = useState('')
  useEffect(() => {
    let live = true
    void invoke<Entry[]>('biggest_files', { drive: place }).then(async (l) => {
      const why = await invoke<(string | null)[]>('device_why_not', { paths: l.map((f) => f.path) })
      if (!live) return
      setBlocked(Object.fromEntries(l.flatMap((f, i) => (why[i] ? [[f.path, why[i]]] : []))))
      setFiles(l)
    })
    return () => void (live = false)
  }, [place, version])
  if (!files) return <p className="note">Reading files…</p>
  const q = query.trim().toLowerCase()
  const shown = files.filter((f) => f.path.toLowerCase().includes(q))
  const check = setPicked && {
    name: (f: Entry) => f.name, on: (f: Entry) => picked.has(f.path), locked: (f: Entry) => blocked[f.path],
    set: (list: Entry[], on: boolean) => {
      const next = new Map(picked)
      for (const f of list) on ? next.set(f.path, { kind: 'path', path: f.path, name: f.name, bytes: f.bytes }) : next.delete(f.path)
      setPicked(next)
    },
  }
  return (
    <div>
      <div className="top">
        <h2>The {files.length} biggest files, {size(files.reduce((n, f) => n + f.bytes, 0))}</h2>
        <input type="search" aria-label="Search files" placeholder="Search names or folders" value={query} onChange={(e) => {
          setQuery(e.target.value)
          // A search must never hide something about to be deleted.
          if (picked.size) setPicked?.(new Map())
        }} />
      </div>
      <Table label="Biggest files" rows={shown} id={(f) => f.path} check={check} onMenu={(e, f) => onMenu(e, { path: f.path, name: f.name, bytes: f.bytes, folder: false })} columns={[
        { title: 'Name', sort: (f) => f.name.toLowerCase(), cell: (f) => <Named name={f.name} path={parentOf(f.path)} notes={setPicked ? [blocked[f.path] ?? careful(f.path, undefined)] : []} /> },
        { title: 'Changed', width: 128, extra: true, sort: (f) => f.modified, cell: (f) => (f.modified ? ago(f.modified) : '') },
        sizeColumn<Entry>((f) => f.bytes),
        actionColumn<Entry>((f) => <button aria-label={`Copy the path of ${f.name}`} onClick={() => copy(f.path)}>Copy path</button>, 122),
      ]} />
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
