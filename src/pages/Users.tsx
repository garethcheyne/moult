import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useState } from 'react'
import { RemoveUsers } from '../dialogs/RemoveUsers'
import { ago, size, type User, type UserSize } from '../model'
import { Named, Table, type Column } from '../parts/Table'
import { Header } from '../parts/ui'

type Report = { computer: string; admin: boolean; users: User[] }
const KIND = { local: 'Local account', work: 'Work account', missing: 'Account no longer found' }

function useReport() {
  const [report, setReport] = useState<Report | null>(null)
  const [error, setError] = useState('')
  const load = useCallback(() => void invoke<Report>('pc_users').then((r) => { setReport(r); setError('') }, (e) => setError(String(e))), [])
  useEffect(load, [load])
  return { report, error, load, setError }
}

const who: Column<User> = {
  title: 'Name', sort: (u) => u.name.toLowerCase(),
  cell: (u) => <Named name={u.name} notes={[KIND[u.account], u.admin && 'administrator', u.locked]} path={u.folder} />,
}
const rest: Column<User>[] = [
  { title: 'Last here', width: 136, sort: (u) => u.lastUsed ?? 0, cell: (u) => (u.lastUsed ? ago(u.lastUsed) : 'Unknown') },
]

/** Who has used this PC. Looking needs no administrator, but removing does. */
export function UsersPage() {
  const { report, error, load, setError } = useReport()
  const [busy, setBusy] = useState(false)
  // The administrator window may have removed someone.
  useEffect(() => {
    window.addEventListener('focus', load)
    return () => window.removeEventListener('focus', load)
  }, [load])
  const open = async () => {
    setBusy(true)
    try {
      setError(await invoke<boolean>('open_users') ? '' : 'Windows wasn’t given permission, so nothing opened.')
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  const free = report?.users.filter((u) => !u.locked).length ?? 0
  return (
    <div>
      <div className="note top">
        <span>When someone leaves, their files and settings stay on the PC. Never delete their folder by hand, because Windows keeps a record that then breaks. Moult has Windows remove both.</span>
        <button className="go" disabled={busy || !free} onClick={open}>{busy ? 'Waiting for Windows…' : 'Open as administrator…'}</button>
      </div>
      {error && <p className="note warn group" role="alert">{error}</p>}
      {report && (
        <section className="group">
          <header><h2>{free ? `${free} user${free > 1 ? 's' : ''} you could remove` : 'Nobody to remove'}</h2></header>
          <Table label="Users of this PC" rows={report.users} id={(u) => u.sid} columns={[who, ...rest]} />
        </section>
      )}
    </div>
  )
}

/** The administrator window: measures everyone, and removes who is ticked. */
export function UsersWindow() {
  const { report, error, load } = useReport()
  const [sizes, setSizes] = useState<Record<string, UserSize>>({})
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set())
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set())
  const [asking, setAsking] = useState(false)
  useEffect(() => {
    if (!report?.admin) return
    let live = true
    void (async () => {
      for (const u of report.users.filter((u) => !u.locked)) {
        if (!live) return
        await invoke<UserSize>('user_size', { sid: u.sid }).then(
          (s) => live && setSizes((all) => ({ ...all, [u.sid]: s })),
          () => live && setFailed((all) => new Set(all).add(u.sid)))
      }
    })()
    return () => void (live = false)
  }, [report])
  const users = report?.users ?? []
  const chosen = users.filter((u) => selected.has(u.sid) && !u.locked)
  const measuring = chosen.some((u) => !sizes[u.sid] && !failed.has(u.sid))
  const free = users.filter((u) => !u.locked)
  const bytes = (list: User[]) => list.reduce((n, u) => n + (sizes[u.sid]?.bytes ?? 0), 0)
  return (
    <div id="app" className="solo" onContextMenu={(e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault() }}>
      <main>
        <Header title="User profiles" about={report ? `${report.computer}${report.admin ? ', running as administrator' : ''}` : 'Asking Windows…'} />
        {error && <p className="note warn" role="alert">{error}</p>}
        {report && !report.admin && <p className="note warn" role="alert">Moult isn’t running as administrator, so it can’t remove anyone. Open this from User profiles in Moult.</p>}
        {report?.admin && (
          <div>
            <Table label="Users of this PC" rows={users} id={(u) => u.sid} columns={[who, ...rest, {
              title: 'Size', width: 104, end: true, sort: (u) => sizes[u.sid]?.bytes ?? 0,
              cell: (u) => <span className="num">{u.locked ? '' : sizes[u.sid] ? size(sizes[u.sid].bytes) : failed.has(u.sid) ? 'Unknown' : '…'}</span>,
            }]}
              check={{
                name: (u) => u.name, on: (u) => selected.has(u.sid), locked: (u) => u.locked ?? undefined,
                set: (list, on) => setSelected((old) => {
                  const next = new Set(old)
                  for (const u of list) on ? next.add(u.sid) : next.delete(u.sid)
                  return next
                }),
              }} />
          </div>
        )}
      </main>
      <footer>
        {chosen.length
          ? <><span><span className="num">{size(bytes(chosen))}</span> from {chosen.length} user{chosen.length > 1 ? 's' : ''}</span>
            <span className="act"><button className="plain" onClick={() => setSelected(new Set())}>Clear</button><button className="go" disabled={measuring} onClick={() => setAsking(true)}>{measuring ? 'Measuring…' : 'Review and remove…'}</button></span></>
          : <span>{report?.admin && (free.length ? `Tick who has left. ${size(bytes(free))} is in ${free.length} user${free.length > 1 ? 's' : ''} you could remove.` : 'There is nobody to remove.')}</span>}
      </footer>
      {asking && report && <RemoveUsers computer={report.computer} users={chosen} sizes={sizes} onClose={(changed) => {
        setAsking(false)
        if (!changed) return
        setSelected(new Set())
        load()
      }} />}
    </div>
  )
}
