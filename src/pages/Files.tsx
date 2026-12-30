import { invoke } from '@tauri-apps/api/core'
import { useEffect, useMemo, useState } from 'react'
import { createPortal } from 'react-dom'
import { ABOUT, ago, careful, parentOf, places, size, type Entry, type Item } from '../model'
import { Named, Table, actionColumn, labelColumn, sizeColumn, type Column } from '../parts/Table'
import { AppTag, type Ctx } from '../parts/ui'

const gitProject = (path: string) => /([^\\]+)\\\.git\\/i.exec(path)?.[1]

/** The largest single files on the drive. */
export function FilesPage({ drive, version, items, reveal, menu, apps, removeMany, busy, bar, noBin }: { drive: string; noBin: boolean; version: number; items: Item[] } & Ctx) {
  const where = useMemo(() => places(items), [items])
  const [files, setFiles] = useState<Entry[] | null>(null)
  const [blocked, setBlocked] = useState<Record<string, string>>({})
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const [query, setQuery] = useState('')
  useEffect(() => {
    let live = true
    void invoke<Entry[]>('biggest_files', { drive }).then(async (list) => {
      const reasons = await invoke<(string | null)[]>('why_not', { paths: list.map((f) => f.path) })
      if (!live) return
      setBlocked(Object.fromEntries(list.flatMap((f, i) => (reasons[i] ? [[f.path, reasons[i]]] : []))))
      setFiles(list)
    })
    return () => void (live = false)
  }, [drive, version])
  if (!files) return <p className="note">Reading files…</p>

  const q = query.trim().toLowerCase()
  const shown = files
    .map((f) => {
      const app = apps.of(f.path)
      const why = blocked[f.path]
      const found = where.kind(f.path)
      // Inside a cache that rebuilds, a database is still only a cache.
      const look = found === 'other' ? careful(f.path, app?.app) : undefined
      return { ...f, app, why, look, kind: why ? 'keep' as const : look ? 'data' as const : found }
    })
    .filter((f) => `${f.path} ${f.app?.app ?? ''}`.toLowerCase().includes(q))
  const free = shown.filter((f) => !f.why)
  // Only what is on screen: a search must never hide something about to be deleted.
  const chosen = free.filter((f) => picked.has(f.path))
  const plain = free.filter((f) => f.kind !== 'data')
  const all = plain.length > 0 && plain.every((f) => picked.has(f.path))
  const bytes = chosen.reduce((n, f) => n + f.bytes, 0)
  type File = (typeof shown)[number]
  const pick = (list: File[], on: boolean) => setPicked((old) => {
    const next = new Set(old)
    for (const f of list) on ? next.add(f.path) : next.delete(f.path)
    return next
  })
  const columns: Column<File>[] = [
    {
      title: 'Name', sort: (f) => f.name.toLowerCase(),
      cell: (f) => {
        const project = gitProject(f.path)
        return <Named name={f.name} path={parentOf(f.path)} notes={[f.why ?? f.look ?? ABOUT[f.name.toLowerCase()]]}
          tags={<>{f.app && <AppTag app={f.app} />}{project && <small className="app">Git history of {project}</small>}</>} />
      },
    },
    labelColumn((f) => f.kind),
    { title: 'Changed', width: 128, extra: true, sort: (f) => f.modified, cell: (f) => (f.modified ? ago(f.modified) : '') },
    sizeColumn((f) => f.bytes),
    actionColumn((f) => <button aria-label={`Show ${f.name} in Explorer`} onClick={() => reveal(f.path)}>Show</button>),
  ]
  const remove = (forGood: boolean) => removeMany(chosen.map(({ path, name, bytes }) => ({ path, name, bytes, folder: false })), forGood)
  return (
    <div>
      <div className="top">
        <h2>The {files.length} biggest files, {size(files.reduce((n, f) => n + f.bytes, 0))}</h2>
        <input type="search" aria-label="Search files" placeholder="Search names, folders or apps" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <div className="picker">
        <label className="check">
          <input type="checkbox" checked={all} disabled={!plain.length} ref={(el) => { if (el) el.indeterminate = chosen.length > 0 && !all }}
            onChange={() => setPicked(all ? new Set() : new Set([...picked, ...plain.map((f) => f.path)]))} />
          Select all {plain.length} ordinary files, {size(plain.reduce((n, f) => n + f.bytes, 0))}
        </label>
      </div>
      <Table label="Biggest files" rows={shown} id={(f) => f.path} columns={columns}
        check={{ name: (f) => f.name, on: (f) => picked.has(f.path), locked: (f) => f.why, set: pick }}
        onMenu={(e, f) => menu(e, { path: f.path, name: f.name, bytes: f.bytes, folder: false })} />
      {!shown.length && <p className="note group">No files match. Clear the search.</p>}
      {bar && createPortal(chosen.length ? (
        <>
          <span><span className="num">{size(bytes)}</span> selected, {chosen.length} file{chosen.length === 1 ? '' : 's'}</span>
          <span className="act">
            <button className="plain" onClick={() => setPicked(new Set())}>Clear</button>
            {!noBin && <button disabled={busy} onClick={() => remove(false)}>Move to Recycle Bin…</button>}
            <button className="go" disabled={busy} onClick={() => remove(true)}>Delete for good…</button>
          </span>
        </>
      ) : <span>{free.length ? 'Tick the files you want to remove. Hold Shift to tick a range.' : 'Nothing here can be removed with Moult.'}</span>, bar)}
    </div>
  )
}
