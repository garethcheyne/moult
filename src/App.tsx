import { Channel, invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  LABEL, ago, canAdd, counted, easy, find, gains, groups, onDrive, size, total, tree,
  type Docker, type Drive, type Item, type Message, type Node, type Outcome, type Safety,
} from './model'
import { Sunburst } from './Sunburst'

type Tab = 'map' | 'dev' | 'docker'
type Info = { drives: Drive[]; roots: string[] }
type Found = { items: Item[]; docker: Docker | null; files: number; badRoots: string[] }
const EMPTY: Found = { items: [], docker: null, files: 0, badRoots: [] }
const TABS: [Tab, string][] = [['map', 'Map'], ['dev', 'Dev caches'], ['docker', 'Docker']]
const THREE_MONTHS = 91 * 86_400_000
const FIRST = 6

export function App() {
  const [info, setInfo] = useState<Info>({ drives: [], roots: [] })
  const [found, setFound] = useState(EMPTY)
  const [scanning, setScanning] = useState(false)
  const [stopped, setStopped] = useState(false)
  const [error, setError] = useState('')
  const [driveName, setDriveName] = useState('')
  const [tab, setTab] = useState<Tab>('map')
  const [focus, setFocus] = useState('drive')
  const [basket, setBasket] = useState<ReadonlySet<string>>(new Set())
  const [dialog, setDialog] = useState<'folders' | 'review' | null>(null)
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
      const finished = await invoke<boolean>('scan', { channel })
      if (live()) setStopped(!finished)
    } catch (e) {
      if (live()) setError(String(e))
    }
    if (live()) setScanning(false)
  }, [])
  useEffect(() => void scan(), [scan])

  const drive = info.drives.find((d) => d.name === driveName) ?? info.drives[0]
  const items = useMemo(() => (drive ? onDrive(found.items, drive.name, found.docker) : []), [found, drive])
  const root = useMemo(() => drive && tree(drive, items), [drive, items])
  const chosen = items.filter((i) => basket.has(i.id) && canAdd(i))
  const ready = items.filter((i) => easy(i) && canAdd(i))
  const rebuilds = ready.filter((i) => i.safety === 'rebuild')

  const toggle = (list: Item[]) =>
    setBasket((old) => {
      const next = new Set(old)
      const on = list.every((i) => next.has(i.id))
      for (const i of list) on ? next.delete(i.id) : next.add(i.id)
      return next
    })
  const reveal = (path: string) => invoke('reveal', { path }).catch((e) => setError(String(e)))
  const ctx: Ctx = { basket, toggle, reveal }

  if (!drive || !root) return <main className="empty">{error || 'Starting…'}</main>
  return (
    <div id="app">
      <nav aria-label="Drives">
        <div className="brand"><Mark />Moult</div>
        <h3>Drives</h3>
        {info.drives.map((d) => (
          <button key={d.name} className="drive" aria-pressed={d === drive} onClick={() => { setDriveName(d.name); setFocus('drive') }}>
            <b>{d.name}</b>
            <span className="gauge"><i style={{ width: `${100 - (100 * d.free) / d.total}%` }} /></span>
            <small className="dim">{size(d.free)} free</small>
          </button>
        ))}
        <h3>Project folders</h3>
        <button className="plain" onClick={() => setDialog('folders')}>
          {info.roots.length === 1 ? '1 folder' : `${info.roots.length} folders`}, change
        </button>
      </nav>
      <main>
        <div className="top">
          <div>
            <h1>{drive.name}</h1>
            <p className="dim">{size(drive.free)} free of {size(drive.total)}</p>
          </div>
          <div className="top">
            <small className="dim" role="status">{scanning && `Scanning, ${found.files.toLocaleString()} files`}</small>
            {scanning
              ? <button onClick={() => invoke('cancel_scan')}>Stop</button>
              : <button onClick={scan}>Scan again</button>}
            <div className="tabs">
              {TABS.map(([k, t]) => <button key={k} aria-pressed={tab === k} onClick={() => setTab(k)}>{t}</button>)}
            </div>
          </div>
        </div>
        {error && <p className="note" role="alert">{error}</p>}
        {stopped && <p className="note" role="status">You stopped the scan, so some items are missing. Scan again for the full picture.</p>}
        {found.badRoots.map((r) => <p key={r} className="note" role="alert">Couldn’t read {r}. Check it in Project folders.</p>)}
        {tab === 'map' && <MapView root={root} focus={focus} setFocus={setFocus} {...ctx} />}
        {tab === 'dev' && <DevView items={items.filter((i) => i.area !== 'docker')} scanning={scanning} roots={info.roots} {...ctx} />}
        {tab === 'docker' && <DockerView docker={found.docker} items={found.items.filter((i) => i.area === 'docker')} {...ctx} />}
      </main>
      <footer>
        {chosen.length ? (
          <>
            <Gains items={chosen} suffix={`in your basket, ${chosen.length} item${chosen.length > 1 ? 's' : ''}`} />
            <span className="act">
              <button className="plain" onClick={() => toggle(chosen)}>Empty basket</button>
              <button className="go" disabled={scanning} onClick={() => setDialog('review')}>{scanning ? 'Scanning…' : 'Review and clean'}</button>
            </span>
          </>
        ) : (
          <>
            <Gains items={ready} suffix={`can go from ${drive.name}`} />
            <button className="go" disabled={!rebuilds.length} onClick={() => toggle(rebuilds)}>
              Add everything that rebuilds
            </button>
          </>
        )}
      </footer>
      {dialog === 'folders' && (
        <Folders roots={info.roots} onClose={() => setDialog(null)} onSave={async (roots) => {
          setDialog(null)
          try {
            await invoke('set_roots', { roots })
            await scan()
          } catch (e) {
            setError(String(e))
          }
        }} />
      )}
      {dialog === 'review' && (
        <Review items={chosen} drive={drive.name} onClose={(cleaned) => {
          setDialog(null)
          if (!cleaned) return
          setBasket(new Set())
          void scan()
        }} />
      )}
    </div>
  )
}

type Ctx = { basket: ReadonlySet<string>; toggle: (i: Item[]) => void; reveal: (path: string) => void }

function Gains({ items, suffix }: { items: Item[]; suffix: string }) {
  const g = gains(items)
  return (
    <span>
      <span className="num">{size(g.drive)}</span> {suffix}
      {g.docker > 0 && <small className="block">Plus {size(g.docker)} inside Docker, which returns to Windows only after a compact</small>}
    </span>
  )
}

const Dot = ({ safety }: { safety: Safety }) => <i className={`dot ${safety}`} />
const Key = () => (
  <div className="key">{(Object.keys(LABEL) as Safety[]).map((s) => <span key={s}><Dot safety={s} />{LABEL[s]}</span>)}</div>
)

function Row({ item, basket, toggle, reveal }: { item: Item } & Ctx) {
  const on = basket.has(item.id)
  const facts = [
    item.note,
    item.lastActive && item.area === 'build' && `active ${ago(item.lastActive)}`,
    item.shared && 'shared with the pnpm store, so removing it frees little',
    item.unreadable > 0 && `${item.unreadable} folder${item.unreadable > 1 ? 's' : ''} couldn’t be read`,
  ].filter(Boolean)
  return (
    <div className="row">
      <div>
        {item.path
          ? <button className="name" title={`Show ${item.path} in Explorer`} onClick={() => reveal(item.path!)}>{item.name}</button>
          : <span className="name">{item.name}</span>}
        <span className="meta"><Dot safety={item.safety} />{LABEL[item.safety]}. {facts.join(', ')}</span>
      </div>
      <span className={item.shared ? 'num dim' : 'num'}>{size(item.bytes)}</span>
      {canAdd(item)
        ? <button className={on ? 'in' : ''} aria-pressed={on} aria-label={`${on ? 'Remove' : 'Add'} ${item.name}`} onClick={() => toggle([item])}>{on ? 'Added' : 'Add'}</button>
        : <small className="dim center">{item.safety === 'keep' ? 'Keep' : item.area === 'docker' ? 'Not yet' : 'By hand'}</small>}
    </div>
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

function summary(n: Node) {
  const g = gains(n.items.filter(easy))
  if (n.id.startsWith('docker')) return g.docker ? `${size(g.docker)} can go inside` : 'nothing to remove'
  return g.drive ? `${size(g.drive)} can go` : 'nothing to remove'
}

function MapView({ root, focus, setFocus, ...ctx }: { root: Node; focus: string; setFocus: (id: string) => void } & Ctx) {
  const found = find(root, focus)
  const path = found.length ? found : [root]
  const here = path[path.length - 1]
  const pick = (n: Node) => {
    if (n.children.length) setFocus(n.id)
    else if (n.items.some(canAdd)) ctx.toggle(n.items)
  }
  const selected = (n: Node) => {
    const can = n.items.filter((i) => easy(i) && canAdd(i))
    return n.items.length === 1 ? ctx.basket.has(n.items[0].id) : can.length > 0 && can.every((i) => ctx.basket.has(i.id))
  }
  return (
    <div className="map">
      <Sunburst root={root} path={path} summary={summary(here)} selected={selected} onPick={pick} />
      <div>
        {path.length > 1 && (
          <div className="crumb">
            {path.map((n, i) => <span key={n.id}>{i > 0 && <span className="dim">/</span>}<button className="plain" onClick={() => setFocus(n.id)}>{n.name}</button></span>)}
          </div>
        )}
        {here.children.some((c) => c.children.length)
          ? here.children.map((c) => (
              <div className="row two" key={c.id}>
                <div>
                  {c.children.length ? <button className="name" onClick={() => setFocus(c.id)}>{c.name}</button> : <span className="name">{c.name}</span>}
                  <span className="meta"><Dot safety={c.safety} />{c.id === 'rest' ? 'Not scanned yet' : summary(c)}</span>
                </div>
                <span className="num">{size(c.bytes)}</span>
              </div>
            ))
          : <Rows key={here.id} items={here.items} {...ctx} />}
        <Key />
      </div>
    </div>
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
        <input type="search" aria-label="Search caches" placeholder="Search projects and caches" value={query} onChange={(e) => setQuery(e.target.value)} />
        <label className="check"><input type="checkbox" checked={old} onChange={(e) => setOld(e.target.checked)} />Unused for 3 months or more</label>
        <Key />
      </div>
      {shared > 0 && <p className="note group">{size(shared)} of node_modules is shared with the pnpm store. It’s counted once, under pnpm store.</p>}
      {groups(shown).map((g) => {
        const can = g.items.filter(easy)
        const all = can.length > 0 && can.every((i) => ctx.basket.has(i.id))
        return (
          <section className="group" key={g.id}>
            <header>
              <h2>{g.name} <span className="dim">{size(g.items.reduce((n, i) => n + i.bytes, 0))}</span></h2>
              {can.length > 0 && <button onClick={() => ctx.toggle(can)}>{all ? 'Remove all' : `Add all that can go, ${size(total(can))}`}</button>}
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

function DockerView({ docker, items, ...ctx }: { docker: Docker | null; items: Item[] } & Ctx) {
  if (!docker) return <p className="note">Asking Docker what it’s using…</p>
  if (docker.state === 'notInstalled') return <p className="note">Docker isn’t installed on this PC.</p>
  if (docker.state === 'notRunning') {
    return (
      <p className="note">
        Docker isn’t running. Start it, then scan again to see what’s inside.
        {docker.diskBytes !== null && ` Its virtual disk takes up ${size(docker.diskBytes)}.`}
      </p>
    )
  }
  const trapped = items.find((i) => i.safety === 'compact')
  return (
    <div>
      <h2>{trapped ? `Docker is holding ${size(trapped.bytes)} it isn’t using` : `Docker is using ${size(total(items))}`}</h2>
      <div className="bar" aria-hidden="true">
        {[...items].sort((a, b) => b.bytes - a.bytes).map((i) => <i key={i.id} style={{ flexGrow: counted(i), background: `var(--${i.safety})` }} />)}
      </div>
      <Key />
      {trapped && docker.diskBytes !== null && docker.usedBytes !== null && (
        <p className="note group">
          The virtual disk takes up {size(docker.diskBytes)}, but holds {size(docker.usedBytes)}. It doesn’t shrink by itself, so
          anything you remove from Docker stays trapped until the disk is compacted. Compacting stops Docker Desktop while it runs.
        </p>
      )}
      {!docker.diskPath && <p className="note group">This Docker engine isn’t Docker Desktop on this PC, so these sizes aren’t part of any drive here.</p>}
      {groups(items).map((g) => (
        <section className="group" key={g.id}>
          <header><h2>{g.name} <span className="dim">{size(g.bytes)}</span></h2></header>
          <Rows items={g.items} {...ctx} />
        </section>
      ))}
    </div>
  )
}

function Dialog({ title, locked, onClose, children }: { title: string; locked?: boolean; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = ref.current!
    if (!d.open) d.showModal()
  }, [])
  return <dialog ref={ref} aria-label={title} onCancel={(e) => locked && e.preventDefault()} onClose={onClose}><div><h2>{title}</h2>{children}</div></dialog>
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
  const freed = done.reduce((n, o) => n + o.freed, 0)
  const problems = done.filter((o) => o.status !== 'cleaned')
  const name = (id: string) => {
    const i = items.find((x) => x.id === id)
    return i ? `${i.group}: ${i.name}` : id
  }
  if (step !== 'review') {
    const busy = step === 'cleaning'
    return (
      <Dialog title={busy ? 'Cleaning…' : `Freed ${size(freed)}`} locked={busy} onClose={() => onClose(true)}>
        <progress max={items.length} value={done.length} aria-label="Items finished" />
        <p role="status">{done.length} of {items.length} items finished{busy && `, ${size(freed)} freed so far`}</p>
        {error && <p className="note" role="alert">{error}</p>}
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
              <span className="meta"><Dot safety={i.safety} />{LABEL[i.safety]}. {i.note}</span>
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
