import { invoke } from '@tauri-apps/api/core'
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { ABOUT, LABEL, ago, canAdd, nameOf, parentOf, places, same, size, type Entry, type Item, type Kind, type Places } from '../model'
import { Sunburst, ZOOM_MS, type Slice } from '../parts/Sunburst'
import { AppTag, Key, type Ctx } from '../parts/ui'

type Props = { root: string; version: number; partial: boolean; used?: number; items: Item[]; start?: string } & Ctx

/** The whole drive: a folder tree beside a map of the same folders. */
export function FoldersPage({ root, version, partial, used, items, start = root, ...ctx }: Props) {
  const [open, setOpen] = useState<ReadonlySet<string>>(() => way(start, root))
  const [focus, setFocus] = useState(start)
  const [map, setMap] = useState<Entry | null>(null)
  const where = useMemo(() => places(items), [items])
  const shown = useRef('')

  // Let the zoom finish before the deeper map replaces it.
  useEffect(() => {
    let live = true
    const wait = shown.current && shown.current !== focus ? new Promise((r) => setTimeout(r, ZOOM_MS)) : null
    void invoke<Entry | null>('folder_map', { path: focus, place: ctx.place }).then(async (e) => {
      await wait
      if (!live) return
      if (e) {
        shown.current = focus
        setMap(e)
      } else if (!partial) setFocus(root) // It’s gone.
    })
    return () => void (live = false)
  }, [focus, version, root, partial, ctx.place])

  const toggle = (path: string) =>
    setOpen((old) => {
      const next = new Set(old)
      if (!next.delete(path)) next.add(path)
      return next
    })
  const go = (path: string) => {
    setFocus(path)
    // Open every folder on the way, so the tree shows the same place.
    setOpen((old) => new Set([...old, ...way(path, root)]))
  }
  const slice = (e: Entry): Slice => {
    const item = where.at(e.path)
    return {
      id: e.path, name: e.name, bytes: e.bytes, kind: where.kind(e.path),
      selected: !!item && ctx.selected.has(item.id), children: e.children.map(slice),
    }
  }
  const folders = useMemo(() => {
    const set = new Set<string>()
    const add = (e: Entry) => { if (e.folder) set.add(e.path); e.children.forEach(add) }
    if (map) add(map)
    return set
  }, [map])
  if (!map) return <p className="note">Reading folders…</p>

  const parent = same(focus, root) ? null : parentOf(focus)
  const can = where.within(focus)
  return (
    <div className="drive-view">
      <div className="tree">
        <div className="tree-row head" aria-hidden="true"><span>Name</span><span className="wide">Files</span><span className="wide">Changed</span><span>Size</span><span>Share of folder</span><span /></div>
        <div role="tree" aria-label={`Folders on ${nameOf(root)}`} onKeyDown={keys}>
          <Folder path={root} level={1} {...{ version, partial, open, toggle, focus, go, where }} total={used} {...ctx} />
        </div>
      </div>
      <div className="map-side">
        <Sunburst
          key={map.path} root={slice(map)} focus={focus}
          summary={can ? `${size(can)} can go` : map.files ? `${map.files.toLocaleString()} files` : ''}
          back={parent ? nameOf(parent) : undefined} onBack={() => parent && go(parent)}
          onMenu={(e, n) => ctx.menu(e, { path: n.id, name: n.name, bytes: n.bytes, folder: folders.has(n.id), item: where.at(n.id) })}
          onPick={(n) => { if (folders.has(n.id)) go(n.id); else if (!ctx.place) void ctx.reveal(n.id) }}
        />
        <Key kinds={['other', 'rebuild', 'download', 'data', 'keep']} />
      </div>
    </div>
  )
}

/** Every folder from a path up to the root, the root left out. */
function way(path: string, root: string) {
  const out = new Set<string>()
  for (let p: string | null = path; p && !same(p, root); p = parentOf(p)) out.add(p)
  return out
}

/** Arrow keys, as in Explorer: up and down move, right opens, left closes. */
function keys(e: KeyboardEvent<HTMLDivElement>) {
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key]
  const row = (e.target as HTMLElement).closest('[role=treeitem]')
  if (step) {
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>('.name')]
    const at = all.findIndex((n) => row?.contains(n))
    all[at + step]?.focus()
    e.preventDefault()
  } else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
    const opened = row?.getAttribute('aria-expanded')
    if (opened === String(e.key === 'ArrowLeft')) row?.querySelector<HTMLElement>('.twist')?.click()
    e.preventDefault()
  }
}

const Icon = ({ folder, kind }: { folder: boolean; kind: Kind }) => (
  <svg className="icon" viewBox="0 0 18 18" aria-hidden="true" fill={`var(--${kind})`}>
    {folder
      ? <path d="M1.5 4.2c0-.9.7-1.7 1.7-1.7h3.5l1.8 2h6.3c1 0 1.7.8 1.7 1.7v7.6c0 .9-.7 1.7-1.7 1.7H3.2c-1 0-1.7-.8-1.7-1.7z" />
      : <path d="M4.2 1.5h6L14.5 6v9c0 .8-.7 1.5-1.5 1.5H4.2c-.8 0-1.4-.7-1.4-1.5V3c0-.8.6-1.5 1.4-1.5z" fillOpacity=".55" />}
  </svg>
)
const Indent = ({ level }: { level: number }) => <>{Array.from({ length: level - 1 }, (_, i) => <i key={i} className="guide" />)}</>

type FolderProps = {
  path: string; level: number; version: number; partial: boolean; total?: number
  open: ReadonlySet<string>; toggle: (p: string) => void; focus: string; go: (p: string) => void; where: Places
} & Ctx

/** What is inside one open folder. */
function Folder({ path, level, total, ...p }: FolderProps) {
  const [entry, setEntry] = useState<Entry | null>(null)
  useEffect(() => {
    let live = true
    void invoke<Entry | null>('folder_list', { path, place: p.place }).then((e) => live && (e || !p.partial) && setEntry(e))
    return () => void (live = false)
  }, [path, p.version, p.partial, p.place])
  if (!entry) return null
  const whole = total ?? entry.bytes
  const rest = entry.bytes - entry.children.reduce((n, c) => n + c.bytes, 0)
  const closed = total ? total - entry.bytes : 0
  return (
    <>
      {entry.children.map((c) => (
        <Line key={c.path} entry={c} level={level} whole={whole} {...p} />
      ))}
      {rest > 2 ** 20 && <Extra level={level} name="Smaller items" bytes={rest} whole={whole} />}
      {closed > 2 ** 28 && (
        <Extra level={level} name={p.partial ? 'Not measured yet' : p.place ? 'Not measured' : 'Protected by Windows'} note={p.partial ? undefined : p.place ? 'Folders this account can’t open, or space shared with another disk' : 'Moult can’t read these folders without administrator rights'} bytes={closed} whole={whole} />
      )}
    </>
  )
}

function Line({ entry: e, level, whole, ...p }: { entry: Entry; whole: number } & Omit<FolderProps, 'path' | 'total'>) {
  const ref = useRef<HTMLDivElement>(null)
  const open = p.open.has(e.path)
  const here = same(p.focus, e.path)
  const item = p.where.at(e.path)
  const can = item ? 0 : p.where.within(e.path)
  const added = !!item && p.selected.has(item.id)
  useEffect(() => {
    if (here) ref.current?.scrollIntoView({ block: 'nearest' })
  }, [here])
  const kind = p.where.kind(e.path)
  const about = ABOUT[e.name.toLowerCase()]
  const app = p.apps.at(e.path)
  const note = item ? LABEL[item.safety] : can > 0 ? `${size(can)} can go` : app ? '' : about
  const more = [e.path, app && (app.missing ? `Made by ${app.app}, which Windows doesn’t list as installed` : app.program ? `${app.app} is installed here` : `Used by ${app.app}`), item?.note, about, e.unreadable > 0 && `${e.unreadable.toLocaleString()} folders inside couldn’t be read`].filter(Boolean).join('\n')
  const press = () => (e.folder ? (here && open ? p.toggle(e.path) : p.go(e.path)) : !p.place && void p.reveal(e.path))
  return (
    <>
      <div ref={ref} className={here ? 'tree-row here' : 'tree-row'} title={more} onContextMenu={(ev) => p.menu(ev, { path: e.path, name: e.name, bytes: e.bytes, folder: e.folder, item })} role="treeitem" aria-level={level} aria-expanded={e.folder ? open : undefined}>
        <span className="tree-name">
          <Indent level={level} />
          {e.folder
            ? <button className="twist" tabIndex={-1} aria-label={`${open ? 'Close' : 'Open'} ${e.name}`} onClick={() => p.toggle(e.path)}>
                <svg className={open ? 'open' : ''} viewBox="0 0 12 12" aria-hidden="true"><path d="M4 2l4 4-4 4" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></svg>
              </button>
            : <span className="twist" />}
          <button className="name" onClick={press}><Icon folder={e.folder} kind={kind} /><span>{e.name}</span></button>
          {app && <AppTag app={app} />}
          {note && <small className={`tag ${item ? item.safety : can > 0 ? 'can' : ''}`}>{note}</small>}
        </span>
        <small className="dim wide">{e.folder && e.files ? e.files.toLocaleString() : ''}</small>
        <small className="dim wide">{e.modified ? ago(e.modified) : ''}</small>
        <span className="num">{size(e.bytes)}</span>
        <Share bytes={e.bytes} whole={whole} kind={kind} />
        {item && canAdd(item)
          ? <button className={added ? 'in' : ''} aria-pressed={added} aria-label={`${added ? 'Remove' : 'Add'} ${e.name}`} onClick={() => p.toggleItems([item])}>{added ? 'Selected' : 'Select'}</button>
          : p.place
            ? <button className="plain show" aria-label={`Copy the path of ${e.name}`} onClick={() => p.reveal(e.path)}>Copy</button>
            : <button className="plain show" aria-label={`Show ${e.name} in Explorer`} onClick={() => p.reveal(e.path)}>Show</button>}
      </div>
      {open && e.folder && <Folder path={e.path} level={level + 1} {...p} />}
    </>
  )
}

function Extra({ level, name, note, bytes, whole }: { level: number; name: string; note?: string; bytes: number; whole: number }) {
  return (
    <div className="tree-row extra" role="treeitem" aria-level={level} title={note}>
      <span className="tree-name"><Indent level={level} /><span className="twist" /><span className="name">{name}</span></span>
      <span className="wide" /><span className="wide" />
      <span className="num">{size(bytes)}</span>
      <Share bytes={bytes} whole={whole} kind="keep" />
      <span />
    </div>
  )
}

function Share({ bytes, whole, kind }: { bytes: number; whole: number; kind: Kind }) {
  const pc = whole ? Math.min(100, (100 * bytes) / whole) : 0
  return <span className="share"><span className="gauge"><i style={{ width: `${pc}%`, background: `var(--${kind})` }} /></span><small className="dim">{pc >= 1 ? `${Math.round(pc)}%` : '<1%'}</small></span>
}
