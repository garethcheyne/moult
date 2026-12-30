import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { AddServer } from './dialogs/AddServer'
import { ProjectFolders } from './dialogs/ProjectFolders'
import { Remove, RemoveMany } from './dialogs/Remove'
import { Review } from './dialogs/Review'
import { Uninstall } from './dialogs/Uninstall'
import { Update } from './dialogs/Update'
import { canAdd, easy, onDrive, owners, shown, size, type Device, type Drive, type Item, type Owned } from './model'
import { CachesPage } from './pages/Caches'
import { DockerPage } from './pages/Docker'
import { FilesPage } from './pages/Files'
import { FoldersPage } from './pages/Folders'
import { GitPage, useRepos } from './pages/Git'
import { HELP_TABS, HelpPage, type HelpTab } from './pages/Help'
import { ServerPage } from './pages/Server'
import { WindowsPage } from './pages/Windows'
import { Menu, actionsFor, menuAt, type MenuAt, type Target } from './parts/Menu'
import { Gains, Header, type Ctx } from './parts/ui'
import { useScan } from './scan'
import { useUpdates } from './updates'

/** `drive` and `server` show whichever one is chosen. The rest are about the whole PC. */
type Page = 'drive' | 'server' | 'git' | 'docker' | 'windows' | 'help'
type Tab = 'folders' | 'files' | 'caches'
const TABS: [Tab, string][] = [['folders', 'Folders'], ['files', 'Biggest files'], ['caches', 'Dev caches']]
const TOOLS: [Page, string, string][] = [
  ['git', 'Git', 'Your repositories, compared with their live remotes'],
  ['docker', 'Docker', 'Images, volumes and build cache'],
  ['windows', 'Windows', 'Space Windows keeps for itself'],
]
const about = (d: Drive) => d.label || (d.kind === 'network' ? 'Network' : d.kind === 'removable' ? 'USB' : '')

export function App() {
  const [page, setPage] = useState<Page>('drive')
  const [tab, setTab] = useState<Tab>('folders')
  const [helpTab, setHelpTab] = useState<HelpTab>('guide')
  const [driveName, setDriveName] = useState('')
  const [devices, setDevices] = useState<Device[]>([])
  const [deviceId, setDeviceId] = useState('')
  const [bar, setBar] = useState<HTMLElement | null>(null)
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set())
  const [menu, setMenu] = useState<MenuAt | null>(null)
  const [dialog, setDialog] = useState<'folders' | 'server' | 'update' | null>(null)
  const [reviewing, setReviewing] = useState<Item[] | null>(null)
  const [removing, setRemoving] = useState<{ target: Target; forGood: boolean } | null>(null)
  const [many, setMany] = useState<{ targets: Target[]; forGood: boolean } | null>(null)
  const [leaving, setLeaving] = useState<Owned | null>(null)
  const s = useScan(driveName)
  const { info, found, owned, drive, version, walking, busy, setError, rescan } = s
  const git = useRepos(page === 'git', info.roots, setError)
  const updates = useUpdates()
  const report = useCallback((e: unknown) => setError(String(e)), [setError])
  useEffect(() => void invoke<Device[]>('devices').then(setDevices, report), [report])

  // Docker's items are on its own page, every other one with its drive.
  const items = useMemo(() => (drive ? onDrive(found.items, drive.name) : []), [found, drive])
  const docker = useMemo(() => found.items.filter((i) => i.area === 'docker'), [found])
  const listed = page === 'docker' ? docker : items
  const chosen = listed.filter((i) => selected.has(i.id) && canAdd(i))
  const ready = listed.filter((i) => easy(i) && canAdd(i))
  const rebuilds = ready.filter((i) => i.safety === 'rebuild')
  const setItems = (list: Item[], on: boolean) => setSelected((old) => {
    const next = new Set(old)
    for (const i of list) on ? next.add(i.id) : next.delete(i.id)
    return next
  })
  const toggleItems = (list: Item[]) => setItems(list, !list.every((i) => selected.has(i.id)))

  const apps = useMemo(() => owners(owned), [owned])
  const leavingFolders = useMemo(() => owned.filter((o) => o.id === leaving?.id), [owned, leaving])
  const closeMenu = useCallback(() => setMenu(null), [])
  if (!drive) return <main className="empty">{s.error || 'Starting…'}</main>

  const reveal = (path: string) => invoke('reveal', { path }).catch(report)
  const emptyBin = (name: string) => async () => {
    if (await invoke<boolean>('empty_bin', { drive: name }).catch(report)) rescan()
  }
  const removed = (paths: string[]) => {
    const bases = paths.map((p) => p.toLowerCase())
    const inside = (path: string | null) => {
      const p = path?.toLowerCase()
      return !!p && bases.some((b) => p === b || p.startsWith(b + '\\'))
    }
    git.setRepos((l) => l.filter((r) => !inside(r.path)))
    void s.forget(inside)
  }
  const ctx: Ctx = {
    apps, busy, bar, selected, toggleItems, setItems, reveal,
    clean: setReviewing,
    removeMany: (targets, forGood) => setMany({ targets, forGood }),
    menu: (e, t) => setMenu(menuAt(e, t)),
  }

  const device = page === 'server' ? devices.find((d) => d.id === deviceId) : undefined
  const tool = TOOLS.find(([p]) => p === page)
  const network = drive.kind === 'network'
  // Caches are only looked for on this PC's own drives.
  const tabs = drive.kind === 'fixed' ? TABS : TABS.slice(0, 2)
  const now = tabs.some(([t]) => t === tab) ? tab : 'folders'
  const system = info.drives.find((d) => d.kind === 'fixed') ?? drive
  const used = drive.total - drive.free
  const chooseFolders = <button className="plain" onClick={() => setDialog('folders')}>Project folders…</button>
  const body = (): ReactNode => {
    if (page === 'git') return <GitPage {...git} version={version} roots={info.roots} items={found.items} {...ctx} />
    if (page === 'docker') return <DockerPage docker={found.docker} items={docker} onRemoved={s.dockerRemoved} onCompacted={rescan} {...ctx} />
    if (page === 'windows') return <WindowsPage drive={system.name} version={version} emptyBin={emptyBin(system.name)} busy={busy} />
    if (now === 'caches') return <CachesPage items={items} scanning={s.scanning} roots={info.roots} {...ctx} />
    if (!version) {
      return <p className="dim">{!drive.total ? `${drive.name} isn’t answering. Turn on the computer or storage box it’s on, then scan again.` : walking ? `Opening ${drive.name}…` : `${drive.name} hasn’t been measured. Scan again to see its folders.`}</p>
    }
    return now === 'folders'
      ? <FoldersPage key={drive.name} root={`${drive.name}\\`} version={version} partial={!!walking || s.stopped} used={network ? undefined : used} items={items} {...ctx} />
      : <FilesPage key={drive.name} drive={drive.name} noBin={drive.kind !== 'fixed'} version={version} items={items} {...ctx} />
  }
  const ownBar = page === 'git' || (page === 'drive' && now === 'files')
  const main = (
    <>
      <main>
        {tool
          ? <Header title={tool[1]} about={tool[2]} status={page === 'git' ? git.checking && `Asking each remote, ${git.repos.length} done…` : busy && 'Scanning…'}
              action={page === 'git'
                ? <>{chooseFolders}<button disabled={git.checking} onClick={() => void git.check()}>Compare again</button></>
                : <button disabled={busy} onClick={rescan}>Scan again</button>} />
          : <Header title={drive.name} tabs={tabs} tab={now} onTab={setTab}
              about={[about(drive), drive.total ? `${size(drive.free)} free of ${size(drive.total)}` : 'Not connected', network && 'view only'].filter(Boolean).join(' · ')}
              extra={now === 'caches' && chooseFolders}
              status={busy && `Scanning, ${(walking?.files || found.files).toLocaleString()} files`}
              action={busy ? <button onClick={() => invoke('cancel_scan')}>Stop</button> : <button onClick={rescan}>Scan again</button>} />}
        {s.error && <p className="note warn" role="alert">{s.error}</p>}
        {s.stopped && <p className="note" role="status">You stopped the scan, so some items are missing. Scan again for the full picture.</p>}
        {found.badRoots.map((r) => <p key={r} className="note" role="alert">Couldn’t read {r}. Choose Project folders to fix it.</p>)}
        {!tool && now !== 'caches' && walking && <progress aria-label={`Reading ${drive.name}`} max={used} value={network ? undefined : walking.bytes} />}
        {body()}
      </main>
      <footer>
        {ownBar ? <div className="bar-slot" ref={setBar} />
          : page === 'windows' ? <span>Windows asks for an administrator before the page file or hibernation changes.</span>
          : network ? <span>View only. Moult doesn’t delete from network drives.</span>
          : chosen.length ? (
            <>
              <Gains items={chosen} suffix={`selected, ${chosen.length} item${chosen.length > 1 ? 's' : ''}`} />
              <span className="act">
                <button className="plain" onClick={() => setItems(chosen, false)}>Clear</button>
                <button className="go" disabled={busy} onClick={() => setReviewing(chosen)}>{busy ? 'Scanning…' : 'Review and clean…'}</button>
              </span>
            </>
          ) : (
            <>
              <Gains items={ready} suffix={`can go from ${page === 'docker' ? 'Docker' : drive.name}`} />
              <button disabled={!rebuilds.length} onClick={() => setItems(rebuilds, true)}>Select everything that rebuilds</button>
            </>
          )}
      </footer>
    </>
  )
  return (
    <div id="app" onContextMenu={(e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault() }}>
      <nav aria-label="Pages">
        <div className="brand"><Mark />Moult</div>
        <h3>Drives, free space</h3>
        {info.drives.map((d) => (
          <button key={d.name} className="drive" title={d.total ? `${d.name} ${about(d)}, ${size(d.free)} free of ${size(d.total)}` : `${d.name} isn’t connected`} aria-pressed={page === 'drive' && d === drive} onClick={() => { setPage('drive'); setDriveName(d.name) }}>
            <span className="line"><b>{d.name}</b><small className="dim">{about(d)}</small><small>{d.total ? size(d.free) : 'Off'}</small></span>
            {d.total > 0 && <span className="gauge"><i style={{ width: `${100 - (100 * d.free) / d.total}%` }} /></span>}
          </button>
        ))}
        <h3>This PC</h3>
        {TOOLS.map(([p, name]) => <button key={p} className="drive" aria-pressed={page === p} onClick={() => setPage(p)}><b>{name}</b></button>)}
        <h3>Servers</h3>
        {devices.map((d) => (
          <button key={d.id} className="drive" aria-pressed={d === device} onClick={() => { setPage('server'); setDeviceId(d.id) }}>
            <b>{d.name}</b>
            <small className="dim">{d.user} at {d.host}</small>
          </button>
        ))}
        <button className="plain" onClick={() => setDialog('server')}>Add a server…</button>
        {updates.news && (
          <button className="drive update" onClick={() => setDialog('update')}>
            <b>Update Moult</b>
            <small>{shown(updates.news.version)} is ready</small>
          </button>
        )}
        <button className="plain last" aria-pressed={page === 'help'} onClick={() => setPage('help')}>Help and about</button>
      </nav>
      {page === 'help'
        ? <main><Header title="Help" about="How Moult works, and what it’s made of" tabs={HELP_TABS} tab={helpTab} onTab={setHelpTab} /><HelpPage tab={helpTab} updates={updates} onUpdate={() => setDialog('update')} /></main>
        : device
        ? <ServerPage key={device.id} device={device} ctx={ctx} onChanged={(d) => setDevices((l) => l.map((x) => (x.id === d.id ? d : x)))} onRemoved={() => {
            setDevices((l) => l.filter((d) => d.id !== device.id))
            setPage('drive')
          }} />
        : main}
      {dialog === 'update' && updates.news && <Update news={updates.news} version={updates.version} onClose={() => setDialog(null)} />}
      {dialog === 'server' && (
        <AddServer onClose={(added) => {
          setDialog(null)
          if (!added) return
          setDevices((l) => [...l, added])
          setDeviceId(added.id)
          setPage('server')
        }} />
      )}
      {dialog === 'folders' && (
        <ProjectFolders roots={info.roots} onClose={() => setDialog(null)} onSave={(roots) => {
          setDialog(null)
          invoke('set_roots', { roots }).then(rescan, report)
        }} />
      )}
      {menu && (
        <Menu at={menu} onClose={closeMenu} actions={actionsFor(menu.target, {
          busy, kind: info.drives.find((d) => menu.target.path.toUpperCase().startsWith(d.name))?.kind ?? 'fixed',
          isSelected: !!menu.target.item && selected.has(menu.target.item.id), reveal, emptyBin: emptyBin(menu.target.path.slice(0, 2)),
          owner: apps.of(menu.target.path), uninstall: setLeaving,
          open: (path) => void invoke('open_folder', { path }).catch(report),
          copy: (path) => void navigator.clipboard.writeText(path).catch(report),
          toggle: (i) => toggleItems([i]),
          clean: (i) => setReviewing([i]),
          remove: (target, forGood) => setRemoving({ target, forGood }),
        })} />
      )}
      {leaving && <Uninstall app={leaving} folders={leavingFolders} onClose={(again) => { setLeaving(null); if (again) rescan() }} />}
      {many && <RemoveMany {...many} onClose={(gone) => { setMany(null); if (gone.length) removed(gone) }} />}
      {removing && <Remove {...removing} onClose={(gone) => { setRemoving(null); if (gone) removed([removing.target.path]) }} />}
      {reviewing && (
        <Review items={reviewing} from={page === 'docker' ? 'Docker' : page === 'git' ? 'your projects' : drive.name} onClose={(cleaned) => {
          setReviewing(null)
          if (!cleaned) return
          setSelected(new Set())
          rescan()
        }} />
      )}
    </div>
  )
}

const Mark = () => (
  <svg viewBox="0 0 64 64" fill="none" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M11.5 54V41a10.25 10.25 0 0 1 20.5 0V54M32 41a10.25 10.25 0 0 1 20.5 0V54" stroke="#ff7461" strokeWidth="9" />
    <path d="M4.5 36A17.5 17.5 0 0 1 32 24.5A17.5 17.5 0 0 1 59.5 36" stroke="#eef7f5" strokeWidth="4.5" transform="rotate(13 59.5 36)" />
  </svg>
)
