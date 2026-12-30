import { invoke } from '@tauri-apps/api/core'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { AddServer } from './dialogs/AddServer'
import { AddRule } from './dialogs/AddRule'
import { Remove, RemoveMany } from './dialogs/Remove'
import { Review } from './dialogs/Review'
import { Uninstall } from './dialogs/Uninstall'
import { Update } from './dialogs/Update'
import { canAdd, easy, onDrive, owners, shown, size, unused, type Device, type Drive, type Item, type Owned, type Watch } from './model'
import { CachesPage } from './pages/Caches'
import { DashboardPage, useServers } from './pages/Dashboard'
import { DockerPage } from './pages/Docker'
import { FilesPage } from './pages/Files'
import { FoldersPage } from './pages/Folders'
import { GitPage, useRepos } from './pages/Git'
import { HELP_TABS, HelpPage, type HelpTab } from './pages/Help'
import { ServerPage } from './pages/Server'
import { SETTINGS_TABS, SettingsPage, type SettingsTab } from './pages/Settings'
import { TidyPage, type TidySettings } from './pages/Tidy'
import { UsersPage } from './pages/Users'
import { WindowsPage } from './pages/Windows'
import { Mark } from './parts/Mark'
import { Menu, actionsFor, menuAt, type MenuAt, type Target } from './parts/Menu'
import { Gains, Header, type Ctx } from './parts/ui'
import { useScan } from './scan'
import { useUpdates } from './updates'

/** `drive` and `server` show whichever one is chosen. The rest are about the whole PC. */
type Page = 'home' | 'caches' | 'drive' | 'server' | 'git' | 'docker' | 'windows' | 'users' | 'tidy' | 'settings' | 'help'
type Tab = 'folders' | 'files'
const TABS: [Tab, string][] = [['folders', 'Folders'], ['files', 'Biggest files']]
const CLEAN: [Page, string, string][] = [
  ['caches', 'Dev caches', 'Package caches and build folders on this PC'],
  ['tidy', 'Old projects', 'Build folders in projects you’ve stopped working on'],
  ['docker', 'Docker', 'Images, volumes and build cache'],
  ['git', 'Git', 'Your repositories, compared with their live remotes'],
]
const OTHER: [Page, string, string][] = [
  ['windows', 'Windows files', 'Space Windows keeps for itself'],
  ['users', 'User profiles', 'People who have signed in to this PC, and what they left behind'],
]
/** Where the prompt and the icon’s menu can open Moult. `watch` is a tab in Settings. */
export type Start = 'home' | 'tidy' | 'docker' | 'watch'
const about = (d: Drive) => d.label || (d.kind === 'network' ? 'Network' : d.kind === 'removable' ? 'USB' : '')

export function App() {
  const [page, setPage] = useState<Page>('home')
  const [tab, setTab] = useState<Tab>('folders')
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('general')
  /** A setting changed that only another scan can show. */
  const [stale, setStale] = useState(false)
  /** Whether the dashboard connects to servers by itself. Unknown until read. */
  const [autoServers, setAutoServers] = useState(false)
  const [tidy, setTidy] = useState<TidySettings>({ on: false, months: 3 })
  const [watch, setWatch] = useState<Watch | null>(null)
  const [treating, setTreating] = useState<string | null>(null)
  const [helpTab, setHelpTab] = useState<HelpTab>('guide')
  const [driveName, setDriveName] = useState('')
  const [devices, setDevices] = useState<Device[]>([])
  const [deviceId, setDeviceId] = useState('')
  const [bar, setBar] = useState<HTMLElement | null>(null)
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set())
  const [menu, setMenu] = useState<MenuAt | null>(null)
  const [dialog, setDialog] = useState<'server' | 'update' | null>(null)
  const [reviewing, setReviewing] = useState<Item[] | null>(null)
  const [removing, setRemoving] = useState<{ target: Target; forGood: boolean } | null>(null)
  const [many, setMany] = useState<{ targets: Target[]; forGood: boolean } | null>(null)
  const [leaving, setLeaving] = useState<Owned | null>(null)
  const s = useScan(driveName)
  const { info, found, owned, drive, version, walking, busy, setError } = s
  const { servers, check } = useServers(page === 'home' && autoServers, devices)
  const rescan = () => { setStale(false); s.rescan() }
  const git = useRepos(page === 'git', info.roots, setError)
  const updates = useUpdates()
  const report = useCallback((e: unknown) => setError(String(e)), [setError])
  useEffect(() => void invoke<Device[]>('devices').then(setDevices, report), [report])
  useEffect(() => void invoke<TidySettings>('tidy').then(setTidy, report), [report])
  useEffect(() => void invoke<Watch>('watch').then(setWatch, report), [report])
  useEffect(() => {
    const go = (to: string) => {
      setPage(to === 'watch' ? 'settings' : (to as Page))
      if (to === 'watch') setSettingsTab('watch')
    }
    if (window.moultPage) go(window.moultPage)
    const off = getCurrentWebviewWindow().listen<Start>('go', (e) => go(e.payload))
    return () => void off.then((f) => f())
  }, [])
  useEffect(() => void invoke<boolean>('auto_servers').then(setAutoServers, report), [report])

  // Docker's items are on its own page, every other one with its drive.
  const items = useMemo(() => (drive ? onDrive(found.items, drive.name) : []), [found, drive])
  const docker = useMemo(() => found.items.filter((i) => i.area === 'docker'), [found])
  const caches = useMemo(() => found.items.filter((i) => i.area !== 'docker'), [found])
  const old = useMemo(() => found.items.filter((i) => unused(i, tidy.months)), [found, tidy.months])
  const listed = page === 'docker' ? docker : page === 'tidy' ? old : page === 'caches' ? caches : items
  const chosen = listed.filter((i) => selected.has(i.id) && canAdd(i))
  const ready = listed.filter((i) => easy(i) && canAdd(i))
  const rebuilds = page === 'tidy' ? ready : ready.filter((i) => i.safety === 'rebuild')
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
  const tool = [...CLEAN, ...OTHER].find(([p]) => p === page)
  const network = drive.kind === 'network'
  const system = info.drives.find((d) => d.kind === 'fixed') ?? drive
  const used = drive.total - drive.free
  const chooseFolders = <button className="plain" onClick={() => { setPage('settings'); setSettingsTab('general') }}>Project folders…</button>
  const body = (): ReactNode => {
    if (page === 'git') return <GitPage {...git} version={version} roots={info.roots} items={found.items} {...ctx} />
    if (page === 'docker') return <DockerPage docker={found.docker} items={docker} onRemoved={s.dockerRemoved} onCompacted={rescan} {...ctx} />
    if (page === 'tidy') {
      return <TidyPage items={old} scanning={s.scanning} tidy={tidy} portable={updates.portable} watching={!!watch?.on} {...ctx}
        setTidy={(t) => void invoke('set_tidy', { on: t.on, months: t.months }).then(() => setTidy(t), report)} />
    }
    if (page === 'windows') return <WindowsPage drive={system.name} version={version} emptyBin={emptyBin(system.name)} busy={busy} />
    if (page === 'users') return <UsersPage />
    if (page === 'caches') return <CachesPage items={caches} scanning={s.scanning} roots={info.roots} {...ctx} />
    if (!version) {
      return <p className="dim">{!drive.total ? `${drive.name} isn’t answering. Turn on the computer or storage box it’s on, then scan again.` : walking ? `Opening ${drive.name}…` : `${drive.name} hasn’t been measured. Scan again to see its folders.`}</p>
    }
    return tab === 'folders'
      ? <FoldersPage key={drive.name} root={`${drive.name}\\`} version={version} partial={!!walking || s.stopped} used={network ? undefined : used} items={items} {...ctx} />
      : <FilesPage key={drive.name} drive={drive.name} noBin={drive.kind !== 'fixed'} version={version} items={items} {...ctx} />
  }
  // Caches are known before the whole disk is read, so cleaning them doesn't wait for that.
  const waits = page === 'caches' || page === 'tidy' ? s.scanning : busy
  const ownBar = page === 'git' || (page === 'drive' && tab === 'files')
  const main = (
    <>
      <main>
        {tool
          ? <Header title={tool[1]} about={tool[2]} status={page === 'users' ? '' : page === 'git' ? git.checking && `Asking each remote, ${git.repos.length} done…` : busy && 'Scanning…'}
              action={page === 'git'
                ? <>{chooseFolders}<button disabled={git.checking} onClick={() => void git.check()}>Compare again</button></>
                : page !== 'users' && <>{page === 'caches' && chooseFolders}<button disabled={busy} onClick={rescan}>Scan again</button></>} />
          : <Header title={drive.name} tabs={TABS} tab={tab} onTab={setTab}
              about={[about(drive), drive.total ? `${size(drive.free)} free of ${size(drive.total)}` : 'Not connected', network && 'view only'].filter(Boolean).join(' · ')}
              status={busy && `Scanning, ${(walking?.files || found.files).toLocaleString()} files`}
              action={busy ? <button onClick={() => invoke('cancel_scan')}>Stop</button> : <button onClick={rescan}>Scan again</button>} />}
        {s.error && <p className="note warn" role="alert">{s.error}</p>}
        {s.stopped && <p className="note" role="status">You stopped the scan, so some items are missing. Scan again for the full picture.</p>}
        {found.badRoots.map((r) => <p key={r} className="note" role="alert">Couldn’t read {r}. Choose Project folders to fix it.</p>)}
        {!tool && walking && <progress aria-label={`Reading ${drive.name}`} max={used} value={network ? undefined : walking.bytes} />}
        {body()}
      </main>
      <footer>
        {ownBar ? <div className="bar-slot" ref={setBar} />
          : page === 'windows' ? <span>Windows asks for an administrator before the page file or hibernation changes.</span>
          : page === 'users' ? <span>Moult removes users only in its administrator window.</span>
          : network && page === 'drive' ? <span>View only. Moult doesn’t delete from network drives.</span>
          : chosen.length ? (
            <>
              <Gains items={chosen} suffix={`selected, ${chosen.length} item${chosen.length > 1 ? 's' : ''}`} />
              <span className="act">
                <button className="plain" onClick={() => setItems(chosen, false)}>Clear</button>
                <button className="go" disabled={waits} onClick={() => setReviewing(chosen)}>{waits ? 'Scanning…' : 'Review and clean…'}</button>
              </span>
            </>
          ) : (
            <>
              <Gains items={ready} suffix={`can go from ${page === 'docker' ? 'Docker' : page === 'tidy' ? 'old projects' : page === 'caches' ? 'this PC' : drive.name}`} />
              <button disabled={!rebuilds.length} onClick={() => setItems(rebuilds, true)}>{page === 'tidy' ? 'Select all' : 'Select everything that rebuilds'}</button>
            </>
          )}
      </footer>
    </>
  )
  const toolButton = ([p, name]: [Page, string, string]) => <button key={p} className="drive" aria-pressed={page === p} onClick={() => setPage(p)}><b>{name}</b></button>
  return (
    <div id="app" onContextMenu={(e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault() }}>
      <nav aria-label="Pages">
        <div className="brand"><Mark /><span>Moult<small>git rid of it</small></span></div>
        <button className="drive" aria-pressed={page === 'home'} onClick={() => setPage('home')}><b>Dashboard</b></button>
        <h3>Clean up</h3>
        {CLEAN.map(toolButton)}
        <h3>Other tools</h3>
        {OTHER.map(toolButton)}
        <h3>Disks, free space</h3>
        {info.drives.filter((d) => d.kind !== 'network').map((d) => (
          <button key={d.name} className="drive" title={d.total ? `${d.name} ${about(d)}, ${size(d.free)} free of ${size(d.total)}` : `${d.name} isn’t connected`} aria-pressed={page === 'drive' && d === drive} onClick={() => { setPage('drive'); setDriveName(d.name) }}>
            <span className="line"><b>{d.name}</b><small className="dim">{about(d)}</small><small>{d.total ? size(d.free) : 'Off'}</small></span>
            {d.total > 0 && <span className="gauge"><i style={{ width: `${100 - (100 * d.free) / d.total}%` }} /></span>}
          </button>
        ))}
        {info.drives.some((d) => d.kind === 'network') && <h3>Network mounts</h3>}
        {info.drives.filter((d) => d.kind === 'network').map((d) => (
          <button key={d.name} className="drive mount" title={d.total ? `${d.name} ${about(d)}, ${size(d.free)} free of ${size(d.total)}` : `${d.name} isn’t connected`} aria-pressed={page === 'drive' && d === drive} onClick={() => { setPage('drive'); setDriveName(d.name) }}>
            <span className="line"><b>{d.name}</b><small className="dim">{about(d)}</small>{!d.total && <small>Off</small>}</span>
          </button>
        ))}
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
        <button className="plain last" aria-pressed={page === 'settings'} onClick={() => setPage('settings')}>Settings</button>
        <button className="plain" aria-pressed={page === 'help'} onClick={() => setPage('help')}>Help and about</button>
      </nav>
      {page === 'home'
        ? (
          <main>
            <Header title="Dashboard" about="Every drive and server Moult knows"
              status={busy && `Scanning this PC, ${(walking?.files || found.files).toLocaleString()} files`}
              action={busy ? <button onClick={() => invoke('cancel_scan')}>Stop</button> : <button onClick={() => { rescan(); for (const d of devices) check(d.id) }}>Check again</button>} />
            {s.error && <p className="note warn" role="alert">{s.error}</p>}
            {s.stopped && <p className="note" role="status">You stopped the scan, so some items are missing. Check again for the full picture.</p>}
            <DashboardPage drives={info.drives} items={found.items} docker={found.docker} scanning={s.scanning} devices={devices} servers={servers} check={check}
              openDrive={(name) => { setPage('drive'); setDriveName(name); setTab('folders') }} openCaches={() => setPage('caches')}
              openDocker={() => setPage('docker')} old={old} months={tidy.months} openTidy={() => setPage('tidy')}
              openServer={(id) => { setPage('server'); setDeviceId(id) }}
              addServer={() => setDialog('server')} />
          </main>
        )
        : page === 'settings'
        ? (
          <main>
            <Header title="Settings" about="What Moult looks for, and what it does when it starts" tabs={SETTINGS_TABS} tab={settingsTab} onTab={setSettingsTab} />
            {stale && <div className="note top" role="status"><span>Scan again to use your changes.</span><button className="go" disabled={busy} onClick={rescan}>{busy ? 'Scanning…' : 'Scan again'}</button></div>}
            <SettingsPage tab={settingsTab} portable={updates.portable}
              watch={watch && { ...watch, builds: tidy.on, months: tidy.months }}
              setWatch={({ builds, months: _, ...w }) => invoke('set_watch', { watch: w, builds }).then(() => { setWatch(w); setTidy((t) => ({ ...t, on: builds })) })}
              roots={info.roots} updates={updates} onChanged={() => setStale(true)}
              servers={{ auto: autoServers, choose: (on) => void invoke('set_auto_servers', { on }).then(() => setAutoServers(on), report) }}
              setRoots={(roots) => void invoke('set_roots', { roots }).then(() => { s.setRoots(roots); setStale(true) }, report)} />
          </main>
        )
        : page === 'help'
        ? <main><Header title="Help" about="How Moult works, updates and licence" tabs={HELP_TABS} tab={helpTab} onTab={setHelpTab} /><HelpPage tab={helpTab} updates={updates} onUpdate={() => setDialog('update')} /></main>
        : device
        ? <ServerPage key={device.id} device={device} ctx={ctx} onChanged={(d) => setDevices((l) => l.map((x) => (x.id === d.id ? d : x)))} onRemoved={() => {
            setDevices((l) => l.filter((d) => d.id !== device.id))
            setPage('home')
          }} />
        : main}
      {dialog === 'update' && updates.news && <Update news={updates.news} version={updates.version} portable={updates.portable} onClose={() => setDialog(null)} />}
      {dialog === 'server' && (
        <AddServer onClose={(added) => {
          setDialog(null)
          if (!added) return
          setDevices((l) => [...l, added])
          setDeviceId(added.id)
          setPage('server')
        }} />
      )}
      {treating && <AddRule path={treating} onClose={(r) => { setTreating(null); if (r) setStale(true) }} />}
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
          treat: (t) => setTreating(t.path),
        })} />
      )}
      {leaving && <Uninstall app={leaving} folders={leavingFolders} onClose={(again) => { setLeaving(null); if (again) rescan() }} />}
      {many && <RemoveMany {...many} onClose={(gone) => { setMany(null); if (gone.length) removed(gone) }} />}
      {removing && <Remove {...removing} onClose={(gone) => { setRemoving(null); if (gone) removed([removing.target.path]) }} />}
      {reviewing && (
        <Review items={reviewing} from={page === 'docker' ? 'Docker' : page === 'git' || page === 'tidy' ? 'your projects' : page === 'caches' ? 'this PC' : drive.name} onClose={(cleaned) => {
          setReviewing(null)
          if (!cleaned) return
          setSelected(new Set())
          rescan()
        }} />
      )}
    </div>
  )
}
