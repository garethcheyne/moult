import { Channel, invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { HostIcon } from './HostIcon'
import { ago, places, size, total, type Item, type Kind, type Repo } from './model'
import { Dialog, ListRow, type Ctx } from './ui'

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

type Props = ReturnType<typeof useRepos> & { version: number; roots: string[]; items: Item[] } & Ctx
type Section = { title: string; about: string; kind: Kind; states: Repo['state'][] }
const SECTIONS: Section[] = [
  { title: 'In sync, safe to remove', about: 'The remote has every commit, and nothing else is here. Clone again to get it back.', kind: 'download', states: ['synced'] },
  { title: 'Pushed, except for local files', about: 'Every commit is on the remote, but files such as .env are only here.', kind: 'data', states: ['extras'] },
  { title: 'Only on this PC', about: 'Commit and push these before you remove them.', kind: 'data', states: ['onlyHere', 'noRemote'] },
  { title: 'Couldn’t be compared', about: 'Moult can’t tell whether these are safe, so it treats them as not.', kind: 'keep', states: ['moved', 'unreachable', 'linked'] },
  { title: 'Not in Git', about: 'Project folders and files with no repository.', kind: 'data', states: ['notGit'] },
]
const FIRST = 8

export function GitView({ repos, setRepos, checking, check, version, roots, items, menu, removeMany, clean, busy, bar }: Props) {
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
  if (!roots.length) return <p className="note">Choose your project folders to compare their repositories.</p>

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
  const remove = (forGood: boolean) => removeMany(removable.map((r) => ({ path: r.path, name: r.name, bytes: r.bytes, folder: true, repo: r.reasons })), forGood)
  const git = repos.filter((r) => r.state !== 'notGit').length
  return (
    <div>
      <div className="top">
        <h2>{git.toLocaleString()} repositories, {(repos.length - git).toLocaleString()} folders not in Git</h2>
        <input type="search" aria-label="Search repositories" placeholder="Search names, hosts or reasons" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <div className="picker">
        <span className="dim" role="status">{checking ? `Asking each remote, ${repos.length} done…` : 'Compared with the live remotes. Each one is asked again before it’s removed.'}</span>
        <button disabled={checking} onClick={() => void check()}>Compare again</button>
      </div>
      {error && <p className="note warn" role="alert">{error}</p>}
      {SECTIONS.map((s) => {
        const list = shown.filter((r) => s.states.includes(r.state))
        const every = list.length > 0 && list.every((r) => r.loose !== null || picked.has(r.path))
        return list.length > 0 && (
          <section className="group" key={s.title}>
            <header>
              <div><h2>{s.title} <span className="dim">{list.length}{sum(list) > 0 && `, ${size(sum(list))}`}</span></h2><p className="dim">{s.about}</p></div>
              <button onClick={() => pick(list.filter((r) => r.loose === null).map((r) => r.path), !every)}>{every ? 'Unselect all' : `Select all ${list.length}`}</button>
            </header>
            <Folded key={q} count={list.length}>{(n) => list.slice(0, n).map((r) => (
              <ListRow key={r.path} wide name={r.name} kind={s.kind} bytes={r.bytes}
                facts={[...r.reasons, r.build.length > 0 && `${size(total(r.build))} of build files can go`, r.branch && `on ${r.branch}`, r.lastCommit !== null && `last commit ${ago(r.lastCommit)}`]}
                check={{ locked: r.loose !== null, on: picked.has(r.path), set: (on) => pick([r.path], on) }}
                onMenu={(e) => r.loose === null && menu(e, { path: r.path, name: r.name, bytes: r.bytes, folder: true })}
                action={
                  <span className="act">
                    {r.state === 'moved' && <button disabled={!!fetching} onClick={() => void fetchOne(r)}>{fetching === r.path ? 'Fetching…' : 'Fetch'}</button>}
                    {r.web && <button aria-label={`Open ${r.name} on ${r.host}`} title={r.web} onClick={() => void open(r.path, 'open_remote')}><HostIcon host={r.host} />{r.host === 'Azure DevOps' ? 'DevOps' : r.host && !r.host.includes('.') ? r.host : 'Remote'}</button>}
                    <button aria-label={`Open the folder of ${r.name}`} title={r.path} onClick={() => void open(r.path, 'open_folder')}>Folder</button>
                  </span>
                } />
            ))}</Folded>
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
            <button disabled={checking || !pushable.length} onClick={() => setPushing(pushable)}>Push {all}{pushable.length}…</button>
            <button disabled={busy || !build.length} onClick={() => clean(build)}>Remove {all}build files, {size(total(build))}…</button>
            <button className="go" disabled={busy || checking || !removable.length} title="Only repositories whose commits are all on the remote" onClick={() => remove(false)}>
              Remove {all}{removable.length} {chosen.length ? 'from this PC' : 'in sync'}…
            </button>
          </span>
        </>, bar)}
      {pushing && <PushMany repos={pushing} onClose={() => setPushing(null)} onDone={(now) => setRepos((l) => l.map((r) => (r.path === now.path ? { ...now, name: r.name } : r)))} />}
    </div>
  )
}

function Folded({ count, children }: { count: number; children: (n: number) => ReactNode }) {
  const [all, setAll] = useState(false)
  return (
    <>
      {children(all ? count : FIRST)}
      {count > FIRST && <button className="plain more" onClick={() => setAll(!all)}>{all ? 'Show fewer' : `Show ${count - FIRST} more`}</button>}
    </>
  )
}

/** Says which branches go where, then pushes them one repository at a time. */
function PushMany({ repos, onClose, onDone }: { repos: Repo[]; onClose: () => void; onDone: (r: Repo) => void }) {
  const [step, setStep] = useState<'ask' | 'busy' | 'done'>('ask')
  const [pushed, setPushed] = useState(0)
  const [failed, setFailed] = useState<{ name: string; why: string }[]>([])
  const stop = useRef(false)
  // Fixed when the dialog opens, so what you confirm is what gets pushed.
  const [list] = useState(repos)
  const go = async () => {
    setStep('busy')
    for (const r of list) {
      if (stop.current) break
      try {
        onDone(await invoke<Repo>('push_repo', { path: r.path, branches: r.push.map((p) => p.branch) }))
        setPushed((n) => n + 1)
      } catch (e) {
        setFailed((f) => [...f, { name: r.name, why: String(e) }])
      }
    }
    setStep('done')
  }
  const count = (n: number) => `${n} repositor${n === 1 ? 'y' : 'ies'}`
  if (step !== 'ask') {
    const busy = step === 'busy'
    const done = pushed + failed.length
    return (
      <Dialog title={busy ? 'Pushing…' : `Pushed ${count(pushed)}`} locked={busy} onClose={onClose}>
        {busy && <progress max={list.length} value={done} aria-label="Finished" />}
        <p role="status">{done} of {list.length} finished{!busy && done < list.length && '. You stopped before the rest'}</p>
        {failed.length > 0 && (
          <>
            <b>Not pushed</b>
            <div className="list" tabIndex={0}>{failed.map((f) => <div className="row one" key={f.name}><div><b>{f.name}</b><span className="meta">{f.why}</span></div></div>)}</div>
          </>
        )}
        <div className="act">{busy ? <button onClick={() => (stop.current = true)}>Stop after this one</button> : <button className="go" onClick={onClose}>Close</button>}</div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Push ${count(list.length)}?`} onClose={onClose}>
      <div className="list" tabIndex={0}>
        {list.map((r) => (
          <div className="row two" key={r.path}>
            <div>
              <b>{r.name}</b>
              {r.push.map((p) => <span className="meta" key={p.branch}>{p.commits} commit{p.commits === 1 ? '' : 's'}: {p.branch} to {p.remote}/{p.to}{p.new && ', a new branch there'}</span>)}
            </div>
            <HostIcon host={r.host} />
          </div>
        ))}
      </div>
      <p className="note">Other people may see these commits, and a push can start builds or releases. Uncommitted changes stay here. Moult never forces a push: if the remote has newer commits, that one is left alone.</p>
      <div className="act">
        <button className="plain" onClick={onClose}>Cancel</button>
        <button className="go" onClick={go}>Push</button>
      </div>
    </Dialog>
  )
}
