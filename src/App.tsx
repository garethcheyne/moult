import { Channel, invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  LABEL, ago, canAdd, easy, gains, groups, onDrive, owners, size, total,
  type Device, type Docker, type Drive, type Item, type Message, type Outcome, type Owned,
} from './model'
import { DockerView } from './DockerView'
import { GitView, useRepos } from './GitView'
import { DriveView, FilesView } from './DriveView'
import { Menu, Remove, RemoveMany, Uninstall, actionsFor, menuAt, type MenuAt, type Target } from './Menu'
import { Dialog, Dot, Key, ListRow, type Ctx } from './ui'
import { NetworkView } from './NetworkView'
import { AddDevice } from './AddDevice'
import { WindowsView } from './WindowsView'

type Tab = 'drive' | 'files' | 'dev' | 'docker' | 'windows' | 'git'
type Info = { drives: Drive[]; roots: string[] }
type Found = { items: Item[]; docker: Docker | null; files: number; badRoots: string[] }
const EMPTY: Found = { items: [], docker: null, files: 0, badRoots: [] }
const TABS: [Tab, string][] = [['drive', 'Folders'], ['files', 'Biggest files'], ['dev', 'Dev caches'], ['git', 'Git'], ['docker', 'Docker'], ['windows', 'Windows']]
const THREE_MONTHS = 91 * 86_400_000
const FIRST = 6

export function App() {
  const [info, setInfo] = useState<Info>({ drives: [], roots: [] })
  const [found, setFound] = useState(EMPTY)
  const [scanning, setScanning] = useState(false)
  const [stopped, setStopped] = useState(false)
  const [error, setError] = useState('')
  const [driveName, setDriveName] = useState('')
  const [tab, setTab] = useState<Tab>('drive')
  const [trees, setTrees] = useState<Record<string, number>>({})
  const [walking, setWalking] = useState<{ files: number; bytes: number } | null>(null)
  const [bar, setBar] = useState<HTMLElement | null>(null)
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set())
  const [dialog, setDialog] = useState<'folders' | 'review' | null>(null)
  const [menu, setMenu] = useState<MenuAt | null>(null)
  const [removing, setRemoving] = useState<{ target: Target; forGood: boolean } | null>(null)
  const [many, setMany] = useState<{ targets: Target[]; forGood: boolean } | null>(null)
  const [owned, setOwned] = useState<Owned[]>([])
  const [leaving, setLeaving] = useState<Owned | null>(null)
  const [devices, setDevices] = useState<Device[]>([])
  const [deviceId, setDeviceId] = useState('')
  const [adding, setAdding] = useState(false)
  const [single, setSingle] = useState<Item[] | null>(null)
  const run = useRef(0)

  const scan = useCallback(async () => {
    const mine = ++run.current
    const live = () => mine === run.current
    let next: Found = EMPTY
    let items: Item[] = []
    let timer = 0
    // Items arrive in bursts, so redraw a few times a second at most.
    const flush = () => {
      timer = 0
      if (live()) setFound({ ...next, items: [...items] })
    }
    const channel = new Channel<Message>()
    channel.onmessage = (m) => {
      if (m.type === 'item') items.push(m.data)
      else if (m.type === 'docker') next = { ...next, docker: m.data }
      else if (m.type === 'files') next = { ...next, files: m.data }
      else next = { ...next, badRoots: [...next.badRoots, m.data] }
      timer ||= window.setTimeout(flush, 200)
    }
    setError('')
    setStopped(false)
    setFound(EMPTY)
    setScanning(true)
    try {
      setInfo(await invoke<Info>('info'))
      // Labels only, so the scan doesn’t wait for them or fail with them.
      invoke<Owned[]>('app_folders').then((o) => live() && setOwned(o), () => {})
      const finished = await invoke<boolean>('scan', { channel })
      if (live()) setStopped(!finished)
    } catch (e) {
      if (live()) setError(String(e))
    }
    if (live()) setScanning(false)
  }, [])
  useEffect(() => void scan(), [scan])
  useEffect(() => void invoke<Device[]>('devices').then(setDevices, (e) => setError(String(e))), [])

  const drive = info.drives.find((d) => d.name === driveName) ?? info.drives[0]
  const items = useMemo(() => (drive ? onDrive(found.items, drive.name, found.docker) : []), [found, drive])

  // Reads every folder on the chosen drive, once per scan.
  const walk = useRef(0)
  const name = drive?.name
  const online = !!drive?.total
  useEffect(() => {
    if (!name || !online || name in trees) return
    const mine = ++walk.current
    const live = () => mine === walk.current
    const channel = new Channel<{ files: number; bytes: number }>()
    channel.onmessage = (w) => {
      if (!live()) return
      setWalking((old) => old && w)
      // A new number makes the folder views read the latest sizes.
      setTrees((t) => ({ ...t, [name]: Date.now() }))
    }
    setTrees((t) => ({ ...t, [name]: 0 }))
    setWalking({ files: 0, bytes: 0 })
    invoke<boolean>('scan_drive', { drive: name, channel })
      .then((ok) => {
        if (!live()) return
        setTrees((t) => ({ ...t, [name]: Date.now() }))
        setWalking(null)
        if (!ok) setStopped(true)
      }, (e) => {
        if (!live()) return
        setTrees((t) => ({ ...t, [name]: 0 }))
        setWalking(null)
        setError(String(e))
      })
  }, [name, online, trees])
  const chosen = items.filter((i) => selected.has(i.id) && canAdd(i))
  const ready = items.filter((i) => easy(i) && canAdd(i))
  const rebuilds = ready.filter((i) => i.safety === 'rebuild')

  const rescan = () => {
    setTrees({})
    void scan()
  }
  const toggleItems = (list: Item[]) =>
    setSelected((old) => {
      const next = new Set(old)
      const on = list.every((i) => next.has(i.id))
      for (const i of list) on ? next.delete(i.id) : next.add(i.id)
      return next
    })
  const reveal = (path: string) => invoke('reveal', { path }).catch((e) => setError(String(e)))
  const closeMenu = useCallback(() => setMenu(null), [])
  const busy = scanning || !!walking
  const apps = useMemo(() => owners(owned), [owned])
  const leavingFolders = useMemo(() => owned.filter((o) => o.id === leaving?.id), [owned, leaving])
  const ctx: Ctx = { apps, busy, clean: (list) => { setSingle(list); setDialog('review') }, removeMany: (targets, forGood) => setMany({ targets, forGood }), bar, selected, toggleItems, reveal, menu: (e, t) => setMenu(menuAt(e, t)) }
  const report = (e: unknown) => setError(String(e))
  const emptyBin = async () => {
    if (drive && (await invoke<boolean>('empty_bin', { drive: drive.name }).catch(report))) rescan()
  }
  /** Takes a deleted path out of view without reading the whole drive again. */
  const removed = async (paths: string[]) => {
    const bases = paths.map((p) => p.toLowerCase())
    const inside = (path: string | null) => {
      const p = path?.toLowerCase()
      return !!p && bases.some((b) => p === b || p.startsWith(b + '\\'))
    }
    git.setRepos((l) => l.filter((r) => !inside(r.path)))
    setFound((f) => ({ ...f, items: f.items.filter((i) => !inside(i.path)) }))
    setInfo(await invoke<Info>('info'))
    if (drive) setTrees((t) => ({ ...t, [drive.name]: Date.now() }))
  }
  /** Docker keeps the space until a compact, so it moves to the trapped part. */
  const dockerRemoved = (gone: Item) => setFound((f) => ({
    ...f,
    docker: f.docker && { ...f.docker, usedBytes: f.docker.usedBytes && Math.max(0, f.docker.usedBytes - gone.bytes) },
    items: f.items.filter((i) => i.id !== gone.id).map((i) => (i.safety === 'compact' ? { ...i, bytes: i.bytes + gone.bytes } : i)),
  }))
  const device = devices.find((d) => d.id === deviceId)
  const git = useRepos(tab === 'git' && !device, info.roots, setError)
  const version = (drive && trees[drive.name]) || 0

  if (!drive) return <main className="empty">{error || 'Starting…'}</main>
  return (
    <div id="app" onContextMenu={(e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault() }}>
      <nav aria-label="Drives">
        <div className="brand"><Mark />Moult</div>
        <h3>Drives</h3>
        {info.drives.map((d) => (
          <button key={d.name} className="drive" aria-pressed={!device && d === drive} onClick={() => { setDeviceId(''); setDriveName(d.name) }}>
            <b>{d.name} <small className="dim">{about(d)}</small></b>
            {d.total > 0 && <span className="gauge"><i style={{ width: `${100 - (100 * d.free) / d.total}%` }} /></span>}
            <small className="dim">{d.total ? `${size(d.free)} free` : 'Not connected'}</small>
          </button>
        ))}
        <h3>Network</h3>
        {devices.map((d) => (
          <button key={d.id} className="drive" aria-pressed={d === device} onClick={() => setDeviceId(d.id)}>
            <b>{d.name}</b>
            <small className="dim">{d.user} at {d.host}</small>
          </button>
        ))}
        <button className="plain" onClick={() => setAdding(true)}>Add a server…</button>
        <h3>Project folders</h3>
        <button className="plain" onClick={() => setDialog('folders')}>
          {info.roots.length === 1 ? '1 folder' : `${info.roots.length} folders`}, change
        </button>
      </nav>
      {device ? (
        <NetworkView key={device.id} device={device} ctx={ctx} onRemoved={() => {
          setDevices((l) => l.filter((d) => d.id !== device.id))
          setDeviceId('')
        }} />
      ) : (
      <>
      <main>
        <div className="top">
          <div>
            <h1>{drive.name}</h1>
            <p className="dim">{[about(drive), drive.total ? `${size(drive.free)} free of ${size(drive.total)}` : 'Not connected', drive.kind === 'network' && 'view only'].filter(Boolean).join(' · ')}</p>
          </div>
          <div className="top">
            <small className="dim" role="status">{busy && `Scanning, ${(walking?.files || found.files).toLocaleString()} files`}</small>
            {busy
              ? <button onClick={() => invoke('cancel_scan')}>Stop</button>
              : <button onClick={rescan}>Scan again</button>}
            <div className="tabs">
              {TABS.map(([k, t]) => <button key={k} aria-pressed={tab === k} onClick={() => setTab(k)}>{t}</button>)}
            </div>
          </div>
        </div>
        {error && <p className="note" role="alert">{error}</p>}
        {stopped && <p className="note" role="status">You stopped the scan, so some items are missing. Scan again for the full picture.</p>}
        {found.badRoots.map((r) => <p key={r} className="note" role="alert">Couldn’t read {r}. Check it in Project folders.</p>)}
        {(tab === 'drive' || tab === 'files') && walking && (
          <progress aria-label={`Reading ${drive.name}`} max={drive.total - drive.free} value={drive.kind === 'network' ? undefined : walking.bytes} />
        )}
        {(tab === 'drive' || tab === 'files') && !version && <p className="dim">{!drive.total ? `${drive.name} isn’t answering. Turn on the computer or storage box it’s on, then scan again.` : walking ? `Opening ${drive.name}…` : `${drive.name} hasn’t been measured. Scan again to see its folders.`}</p>}
        {tab === 'drive' && version > 0 && <DriveView key={drive.name} root={`${drive.name}\\`} version={version} partial={!!walking || stopped} used={drive.kind === 'network' ? undefined : drive.total - drive.free} items={items} {...ctx} />}
        {tab === 'files' && version > 0 && <FilesView key={drive.name} drive={drive.name} noBin={drive.kind !== 'fixed'} version={version} items={items} {...ctx} />}
        {tab === 'dev' && <DevView items={items.filter((i) => i.area !== 'docker')} scanning={scanning} roots={info.roots} {...ctx} />}
        {tab === 'git' && <GitView {...git} version={version} roots={info.roots} items={found.items} {...ctx} />}
        {tab === 'docker' && <DockerView docker={found.docker} items={found.items.filter((i) => i.area === 'docker')} onRemoved={dockerRemoved} onCompacted={rescan} {...ctx} />}
        {tab === 'windows' && <WindowsView drive={drive.name} version={version} emptyBin={emptyBin} busy={busy} />}
      </main>
      <footer>
        {tab === 'files' || tab === 'git' ? <div className="bar-slot" ref={setBar} /> : chosen.length ? (
          <>
            <Gains items={chosen} suffix={`selected, ${chosen.length} item${chosen.length > 1 ? 's' : ''}`} />
            <span className="act">
              <button className="plain" onClick={() => toggleItems(chosen)}>Clear</button>
              <button className="go" disabled={busy} onClick={() => setDialog('review')}>{busy ? 'Scanning…' : 'Review and clean…'}</button>
            </span>
          </>
        ) : (
          <>
            <Gains items={ready} suffix={`can go from ${drive.name}`} />
            <button className="go" disabled={!rebuilds.length} onClick={() => toggleItems(rebuilds)}>
              Select everything that rebuilds
            </button>
          </>
        )}
      </footer>
      </>
      )}
      {adding && (
        <AddDevice onClose={(added) => {
          setAdding(false)
          if (!added) return
          setDevices((l) => [...l, added])
          setDeviceId(added.id)
        }} />
      )}
      {dialog === 'folders' && (
        <Folders roots={info.roots} onClose={() => setDialog(null)} onSave={async (roots) => {
          setDialog(null)
          try {
            await invoke('set_roots', { roots })
            rescan()
          } catch (e) {
            setError(String(e))
          }
        }} />
      )}
      {menu && (
        <Menu at={menu} onClose={closeMenu} actions={actionsFor(menu.target, {
          busy, kind: drive.kind, isSelected: !!menu.target.item && selected.has(menu.target.item.id), reveal, emptyBin,
          owner: apps.of(menu.target.path), uninstall: setLeaving,
          open: (path) => void invoke('open_folder', { path }).catch(report),
          copy: (path) => void navigator.clipboard.writeText(path).catch(report),
          toggle: (i) => toggleItems([i]),
          clean: (i) => { setSingle([i]); setDialog('review') },
          remove: (target, forGood) => setRemoving({ target, forGood }),
        })} />
      )}
      {leaving && (
        <Uninstall app={leaving} folders={leavingFolders} onClose={(again) => {
          setLeaving(null)
          if (again) rescan()
        }} />
      )}
      {many && (
        <RemoveMany {...many} onClose={(gone) => {
          setMany(null)
          if (gone.length) void removed(gone)
        }} />
      )}
      {removing && (
        <Remove {...removing} onClose={(gone) => {
          const { path } = removing.target
          setRemoving(null)
          if (gone) void removed([path])
        }} />
      )}
      {dialog === 'review' && (
        <Review items={single ?? chosen} drive={drive.name} onClose={(cleaned) => {
          setDialog(null)
          setSingle(null)
          if (!cleaned) return
          setSelected(new Set())
          rescan()
        }} />
      )}
    </div>
  )
}

const about = (d: Drive) => d.label || (d.kind === 'network' ? 'Network' : d.kind === 'removable' ? 'USB' : '')

function Gains({ items, suffix }: { items: Item[]; suffix: string }) {
  const g = gains(items)
  return (
    <span>
      <span className="num">{size(g.drive || g.docker)}</span> {suffix}
      {!g.drive && g.docker > 0 && <small className="block">Inside Docker. It returns to Windows only after a compact</small>}
      {g.drive > 0 && g.docker > 0 && <small className="block">Plus {size(g.docker)} inside Docker, which returns to Windows only after a compact</small>}
    </span>
  )
}

function Row({ item, selected, toggleItems, reveal, menu }: { item: Item } & Ctx) {
  const { path } = item
  const add = canAdd(item)
  return (
    <ListRow name={item.name} kind={item.safety} bytes={item.bytes} faint={item.shared}
      facts={[
        item.note,
        item.lastActive !== null && item.area === 'build' && `active ${ago(item.lastActive)}`,
        item.shared && 'shared with the pnpm store, so removing it frees little',
        item.unreadable > 0 && `${item.unreadable} folder${item.unreadable > 1 ? 's' : ''} couldn’t be read`,
        !add && item.safety === 'data' && 'right-click to delete it',
      ]}
      check={{ on: selected.has(item.id), locked: !add, set: () => toggleItems([item]) }}
      action={path && <button aria-label={`Show ${item.name} in Explorer`} onClick={() => reveal(path)}>Show</button>}
      onMenu={(e) => path && !item.name.startsWith('Temp') && menu(e, { path, name: item.name, bytes: item.bytes, folder: true, item })} />
  )
}

/** Rows, largest first, with the long tail folded away. */
function Rows({ items, ...ctx }: { items: Item[] } & Ctx) {
  const [all, setAll] = useState(false)
  const sorted = [...items].sort((a, b) => b.bytes - a.bytes)
  const rest = sorted.slice(FIRST)
  return (
    <>
      {(all ? sorted : sorted.slice(0, FIRST)).map((i) => <Row key={i.id} item={i} {...ctx} />)}
      {rest.length > 0 && (
        <button className="plain more" onClick={() => setAll(!all)}>
          {all ? 'Show fewer' : `Show ${rest.length} more, ${size(rest.reduce((n, i) => n + i.bytes, 0))}`}
        </button>
      )}
    </>
  )
}

function DevView({ items, scanning, roots, ...ctx }: { items: Item[]; scanning: boolean; roots: string[] } & Ctx) {
  const [query, setQuery] = useState('')
  const [old, setOld] = useState(false)
  const q = query.trim().toLowerCase()
  const shown = items.filter((i) =>
    `${i.group} ${i.name} ${i.note}`.toLowerCase().includes(q) && (!old || (i.lastActive !== null && Date.now() - i.lastActive > THREE_MONTHS)))
  const shared = items.filter((i) => i.shared).reduce((n, i) => n + i.bytes, 0)
  return (
    <div>
      <div className="top">
        <h2>Caches and build output, {size(total(items))}</h2>
        <input type="search" aria-label="Search caches" placeholder="Search projects and caches" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <div className="picker">
        <label className="check"><input type="checkbox" checked={old} onChange={(e) => setOld(e.target.checked)} />Show only what’s been unused for 3 months or more</label>
        <Key kinds={['rebuild', 'download', 'data', 'keep']} />
      </div>
      {shared > 0 && <p className="note group">{size(shared)} of node_modules is shared with the pnpm store. It’s counted once, under pnpm store.</p>}
      {groups(shown).map((g) => {
        const can = g.items.filter(easy)
        const all = can.length > 0 && can.every((i) => ctx.selected.has(i.id))
        return (
          <section className="group" key={g.id}>
            <header>
              <h2>{g.name} <span className="dim">{size(g.items.reduce((n, i) => n + i.bytes, 0))}</span></h2>
              {can.length > 0 && <button onClick={() => ctx.toggleItems(can)}>{all ? 'Unselect all' : `Select all that can go, ${size(total(can))}`}</button>}
            </header>
            <Rows items={g.items} {...ctx} />
          </section>
        )
      })}
      {!shown.length && (
        <p className="note group">
          {scanning ? 'Looking for caches…' : items.length ? 'No caches match. Clear the search or the filter.' : roots.length ? 'No developer caches on this drive.' : 'Choose your project folders to find build output.'}
        </p>
      )}
    </div>
  )
}

function Folders({ roots, onClose, onSave }: { roots: string[]; onClose: () => void; onSave: (r: string[]) => void }) {
  const [list, setList] = useState(roots)
  const add = async () => {
    const p = await invoke<string | null>('pick_folder')
    if (p) setList((l) => (l.includes(p) ? l : [...l, p]))
  }
  return (
    <Dialog title="Project folders" onClose={onClose}>
      <p>Moult searches these folders, and everything inside them, for build output and installed packages.</p>
      <div>
        {list.map((r) => (
          <div className="row two" key={r}>
            <code>{r}</code>
            <button aria-label={`Remove ${r}`} onClick={() => setList(list.filter((x) => x !== r))}>Remove</button>
          </div>
        ))}
        {!list.length && <p className="dim">No folders yet.</p>}
      </div>
      <button onClick={add}>Add a folder</button>
      <div className="act">
        <button className="plain" onClick={onClose}>Cancel</button>
        <button className="go" onClick={() => onSave(list)}>Save and scan</button>
      </div>
    </Dialog>
  )
}

function Review({ items: chosen, drive, onClose }: { items: Item[]; drive: string; onClose: (cleaned: boolean) => void }) {
  // Fixed when the dialog opens, so what you confirm is what gets cleaned.
  const [items] = useState(() => [...chosen].sort((a, b) => b.bytes - a.bytes))
  const [copied, setCopied] = useState('')
  const [step, setStep] = useState<'review' | 'cleaning' | 'done'>('review')
  const [done, setDone] = useState<Outcome[]>([])
  const [error, setError] = useState('')
  const copy = () =>
    navigator.clipboard.writeText(items.map((i) => `${size(i.bytes)}\t${LABEL[i.safety]}\t${i.command ?? i.path ?? i.name}`).join('\n'))
      .then(() => setCopied('Copied'), () => setCopied('Couldn’t copy'))
  const clean = async () => {
    setStep('cleaning')
    const channel = new Channel<Outcome>()
    channel.onmessage = (o) => setDone((d) => [...d, o])
    try {
      await invoke('clean', { ids: items.map((i) => i.id), channel })
    } catch (e) {
      setError(String(e))
    }
    setStep('done')
  }
  const inDocker = new Set(items.filter((i) => i.area === 'docker').map((i) => i.id))
  const sum = (docker: boolean) => done.filter((o) => inDocker.has(o.id) === docker).reduce((n, o) => n + o.freed, 0)
  const freed = sum(false)
  const hidden = sum(true)
  const problems = done.filter((o) => o.status !== 'cleaned')
  const name = (id: string) => {
    const i = items.find((x) => x.id === id)
    return i ? `${i.group}: ${i.name}` : id
  }
  if (step !== 'review') {
    const busy = step === 'cleaning'
    return (
      <Dialog title={busy ? 'Cleaning…' : freed || !hidden ? `Freed ${size(freed)}` : 'Finished'} locked={busy} onClose={() => onClose(true)}>
        <progress max={items.length} value={done.length} aria-label="Items finished" />
        <p role="status">{done.length} of {items.length} items finished{busy && `, ${size(freed)} freed so far`}</p>
        {error && <p className="note" role="alert">{error}</p>}
        {!busy && hidden > 0 && <p className="note">{size(hidden)} was removed inside Docker. Compact its disk on the Docker page to get that back in Windows.</p>}
        {problems.length > 0 && (
          <>
            <b>Not fully cleaned</b>
            <div className="list" tabIndex={0}>
              {problems.map((o) => <div className="row one" key={o.id}><div><b>{name(o.id)}</b><span className="meta">{o.reason}</span></div></div>)}
            </div>
          </>
        )}
        <div className="act">
          {busy
            ? <button onClick={() => invoke('cancel_clean')}>Stop after the current items</button>
            : <button className="go" onClick={() => onClose(true)}>Close and scan again</button>}
        </div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Clean ${items.length} item${items.length === 1 ? '' : 's'} from ${drive}?`} onClose={() => onClose(false)}>
      <Gains items={items} suffix="would be freed" />
      <div className="list" tabIndex={0}>
        {items.map((i) => (
          <div className="row two" key={i.id}>
            <div>
              <b>{i.group}: {i.name}</b>
              <span className="meta"><Dot kind={i.safety} />{LABEL[i.safety]}. {i.note}</span>
              <code>{i.clean.startsWith('command') ? `Runs ${i.command}` : i.path}</code>
            </div>
            <span className="num">{size(i.bytes)}</span>
          </div>
        ))}
      </div>
      <p className="note">This deletes for good, not to the Recycle Bin. Close dev servers and builds first: folders in use are skipped.</p>
      <div className="act">
        <button className="plain" onClick={copy}>{copied || 'Copy list'}</button>
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        <button className="go" onClick={clean}>Delete for good</button>
      </div>
    </Dialog>
  )
}

const Mark = () => (
  <svg viewBox="0 0 64 64" fill="none" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M11.5 54V41a10.25 10.25 0 0 1 20.5 0V54M32 41a10.25 10.25 0 0 1 20.5 0V54" stroke="#ff7461" strokeWidth="9" />
    <path d="M4.5 36A17.5 17.5 0 0 1 32 24.5A17.5 17.5 0 0 1 59.5 36" stroke="#eef7f5" strokeWidth="4.5" transform="rotate(13 59.5 36)" />
  </svg>
)
