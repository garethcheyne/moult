import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { HostIcon } from '../parts/HostIcon'
import { ago, places, size, total, type Item, type Kind, type Repo } from '../model'
import { PushMany } from '../dialogs/Push'
import { Named, Project, Table, actionColumn, sizeColumn, type Column } from '../parts/Table'
import { Dot, type Ctx } from '../parts/ui'

/** Compares the repositories once the page is first opened, and keeps the answers. */
export function useRepos(open: boolean, roots: string[], fail: (e: string) => void) {
  const [repos, setRepos] = useState<Repo[]>([])
  const [checking, setChecking] = useState(false)
  const done = useRef('')
  const key = roots.join('|')
  const check = useCallback(async () => {
    done.current = key
    const mine = key
    const list: Repo[] = []
    let timer = 0
    const flush = () => {
      timer = 0
      if (done.current === mine) setRepos([...list])
    }
    const channel = new Channel<Repo>()
    channel.onmessage = (r) => {
      list.push(r)
      timer ||= window.setTimeout(flush, 200)
    }
    setRepos([])
    setChecking(true)
    // Another check has taken over if this one didn’t finish.
    const finished = await invoke<boolean>('scan_repos', { channel }).catch((e) => { fail(String(e)); return true })
    if (finished) setChecking(false)
  }, [key, fail])
  useEffect(() => {
    if (open && key && done.current !== key) void check()
  }, [open, key, check])
  return { repos, setRepos, checking, check }
}

type Props = Omit<ReturnType<typeof useRepos>, 'check'> & { version: number; roots: string[]; items: Item[] } & Ctx
type Section = { title: string; about: string; kind: Kind; states: Repo['state'][] }
const SECTIONS: Section[] = [
  { title: 'In sync, safe to remove', about: 'The remote has every commit, and nothing else is here. Clone again to get it back.', kind: 'download', states: ['synced'] },
  { title: 'Pushed, except for local files', about: 'Every commit is on the remote, but files such as .env are only here.', kind: 'data', states: ['extras'] },
  { title: 'Only on this PC', about: 'Commit and push these before you remove them.', kind: 'data', states: ['onlyHere', 'noRemote'] },
  { title: 'Couldn’t be compared', about: 'Moult can’t tell whether these are safe, so it treats them as not.', kind: 'keep', states: ['moved', 'unreachable', 'linked'] },
  { title: 'Not in Git', about: 'Project folders and files with no repository.', kind: 'data', states: ['notGit'] },
]
const FIRST = 8

export function GitPage({ repos, setRepos, checking, version, roots, items, menu, removeMany, clean, busy, bar }: Props) {
  const [sizes, setSizes] = useState<Record<string, number>>({})
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const [query, setQuery] = useState('')
  const [fetching, setFetching] = useState('')
  const [error, setError] = useState('')
  const [pushing, setPushing] = useState<Repo[] | null>(null)
  const where = useMemo(() => places(items), [items])
  useEffect(() => {
    let live = true
    const paths = repos.map((r) => r.path)
    void invoke<number[]>('sizes', { paths }).then((n) => live && setSizes(Object.fromEntries(paths.map((p, i) => [p, n[i]]))))
    return () => void (live = false)
  }, [repos, version])
  if (!roots.length) return <p className="note">Add your project folders in Settings to compare their repositories.</p>

  const q = query.trim().toLowerCase()
  const shown = repos
    .filter((r) => `${r.name} ${r.host ?? ''} ${r.reasons.join(' ')}`.toLowerCase().includes(q))
    .map((r) => ({ ...r, bytes: r.loose ?? sizes[r.path] ?? 0, build: r.loose === null ? where.inside(r.path) : [] }))
    .sort((a, b) => b.bytes - a.bytes || a.name.localeCompare(b.name))
  const can = (r: Repo) => r.state === 'synced' || r.state === 'extras'
  // Only what is on screen: a search must never hide something about to be deleted.
  const chosen = shown.filter((r) => picked.has(r.path))
  // With nothing ticked, the buttons mean everything on screen, but only what is fully in sync goes.
  const scope = chosen.length ? chosen : shown
  const pushable = scope.filter((r) => r.push.length)
  const removable = scope.filter((r) => (chosen.length ? can(r) : r.state === 'synced'))
  // A repository inside another shares its build files, so count each once.
  const build = [...new Set(scope.flatMap((r) => r.build))]
  const all = chosen.length ? '' : 'all '
  const sum = (list: { bytes: number }[]) => list.reduce((n, r) => n + r.bytes, 0)
  const pick = (paths: string[], on: boolean) => setPicked((old) => {
    const next = new Set(old)
    for (const p of paths) on ? next.add(p) : next.delete(p)
    return next
  })
  const open = (path: string, command: string) => invoke(command, { path }).catch((e) => setError(String(e)))
  const fetchOne = async (r: Repo) => {
    setFetching(r.path)
    setError('')
    try {
      const now = await invoke<Repo>('fetch_repo', { path: r.path })
      setRepos((l) => l.map((x) => (x.path === r.path ? { ...now, name: r.name } : x)))
    } catch (e) {
      setError(`${r.name}: ${String(e)}`)
    }
    setFetching('')
  }
  const remove = (forGood: boolean) => removeMany(removable.map((r) => ({ path: r.path, name: r.name, bytes: r.bytes, folder: true, repo: r.local })), forGood)
  type Row = (typeof shown)[number]
  const name: Column<Row> = {
    title: 'Name', sort: (r) => r.name.toLowerCase(),
    cell: (r) => <Named name={<Project name={r.name} />} notes={[...r.reasons, total(r.build) >= 2 ** 20 && `${size(total(r.build))} of build files can go`]} />,
  }
  const branch: Column<Row> = { title: 'Branch', width: 150, extra: true, sort: (r) => r.branch ?? '', cell: (r) => r.branch }
  const last: Column<Row> = { title: 'Last commit', width: 128, sort: (r) => r.lastCommit ?? 0, cell: (r) => (r.lastCommit !== null ? ago(r.lastCommit) : '') }
  // The scan keeps no size for folders under 1 MB, and has none until it gets there.
  const bytes: Column<Row> = { ...sizeColumn<Row>((r) => r.bytes), cell: (r) => <span className="num">{r.bytes ? size(r.bytes) : version ? 'under 1 MB' : '–'}</span> }
  // Only repositories that moved on have a third button.
  const actions = (wide: boolean) => actionColumn<Row>((r) => (
    <span className="act">
      {r.state === 'moved' && <button disabled={!!fetching} onClick={() => void fetchOne(r)}>{fetching === r.path ? 'Fetching…' : 'Fetch'}</button>}
      {r.web && <button aria-label={`Open ${r.name} on ${r.host}`} title={r.web} onClick={() => void open(r.path, 'open_remote')}><HostIcon host={r.host} />{r.host === 'Azure DevOps' ? 'DevOps' : r.host && !r.host.includes('.') ? r.host : 'Remote'}</button>}
      <button aria-label={`Open the folder of ${r.name}`} title={r.path} onClick={() => void open(r.path, 'open_folder')}>Folder</button>
    </span>
  ), wide ? 306 : 216)
  const git = repos.filter((r) => r.state !== 'notGit').length
  return (
    <div>
      <div className="top">
        <h2>{git.toLocaleString()} repositories, {(repos.length - git).toLocaleString()} folders not in Git</h2>
        <input type="search" aria-label="Search repositories" placeholder="Search names, hosts or reasons" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <p className="dim">Each repository is asked again before it’s removed.</p>
      {error && <p className="note warn" role="alert">{error}</p>}
      {SECTIONS.map((s) => {
        const list = shown.filter((r) => s.states.includes(r.state))
        const every = list.length > 0 && list.every((r) => r.loose !== null || picked.has(r.path))
        return list.length > 0 && (
          <section className="group" key={s.title}>
            <header>
              <div><h2><Dot kind={s.kind} />{s.title} <span className="dim">{list.length}{sum(list) > 0 && ` · ${size(sum(list))}`}</span></h2><p className="dim">{s.about}</p></div>
              {/* These hold files that are only here, so each is ticked by hand. */}
              {!s.states.includes('extras') && <button onClick={() => pick(list.filter((r) => r.loose === null).map((r) => r.path), !every)}>{every ? 'Unselect all' : `Select all ${list.length}`}</button>}
            </header>
            <Table key={q} label={s.title} rows={list} id={(r) => r.path} first={FIRST} columns={s.states[0] === 'notGit' ? [name, bytes, actions(false)] : [name, branch, last, bytes, actions(s.states.includes('moved'))]}
              check={{ name: (r) => r.name, on: (r) => picked.has(r.path), locked: (r) => (r.loose !== null ? 'Loose files. Open the folder to sort them out' : undefined), set: (rows, on) => pick(rows.map((r) => r.path), on) }}
              onMenu={(e, r) => { if (r.loose === null) menu(e, { path: r.path, name: r.name, bytes: r.bytes, folder: true, ...(can(r) ? { repo: r.local } : { risks: r.reasons }) }) }} />
          </section>
        )
      })}
      {!shown.length && !checking && <p className="note group">{q ? 'Nothing matches. Clear the search.' : 'No projects in your project folders.'}</p>}
      {bar && createPortal(
        <>
          <span>{chosen.length
            ? <><span className="num">{chosen.length}</span> selected, {size(sum(chosen))}</>
            : 'Tick some, or use these buttons for everything shown.'}</span>
          <span className="act">
            {chosen.length > 0 && <button className="plain" onClick={() => setPicked(new Set())}>Clear</button>}
            <button disabled={checking || !pushable.length} onClick={() => setPushing(pushable)}>Push {all}{pushable.length || ''}…</button>
            <button disabled={busy || !build.length} onClick={() => clean(build)}>Remove {all}build files{build.length > 0 && `, ${size(total(build))}`}…</button>
            <button className="go" disabled={busy || checking || !removable.length} title="Only repositories whose commits are all on the remote" onClick={() => remove(false)}>
              Remove {all}{removable.length || ''} {chosen.length ? 'from this PC' : 'in sync'}…
            </button>
          </span>
        </>, bar)}
      {pushing && <PushMany repos={pushing} onClose={() => setPushing(null)} onDone={(now) => setRepos((l) => l.map((r) => (r.path === now.path ? { ...now, name: r.name } : r)))} />}
    </div>
  )
}
