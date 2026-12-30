import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useState } from 'react'
import { size, type Outcome, type User, type UserSize } from '../model'
import { Dialog, Problems } from '../parts/ui'

/** Says what goes, asks for this PC’s name, then has Windows remove them. */
export function RemoveUsers({ computer, users, sizes, onClose }: { computer: string; users: User[]; sizes: Record<string, UserSize>; onClose: (changed: boolean) => void }) {
  const local = users.filter((u) => u.account === 'local' && !u.keepAccount)
  const kept = users.filter((u) => u.account === 'local' && u.keepAccount)
  const work = users.filter((u) => u.account === 'work')
  const [accounts, setAccounts] = useState(true)
  const [typed, setTyped] = useState('')
  const [step, setStep] = useState<'ask' | 'busy' | 'done'>('ask')
  const [error, setError] = useState('')
  const [done, setDone] = useState<Outcome[]>([])
  const nameOf = (id: string) => users.find((u) => u.sid === id)?.name ?? id
  const go = async () => {
    setStep('busy')
    const channel = new Channel<Outcome>()
    channel.onmessage = (o) => setDone((d) => [...d, o])
    try {
      await invoke('remove_users', { typed, list: users.map((u) => ({ sid: u.sid, account: accounts && local.includes(u), bytes: sizes[u.sid]?.bytes ?? 0 })), channel })
    } catch (e) {
      setError(String(e))
    }
    setStep('done')
  }
  if (step !== 'ask') {
    const busy = step === 'busy'
    const gone = done.filter((o) => o.status === 'cleaned')
    return (
      <Dialog title={busy ? 'Removing users…' : gone.length ? `Removed ${gone.length} user${gone.length > 1 ? 's' : ''}, about ${size(gone.reduce((n, o) => n + o.freed, 0))} freed` : 'Nobody was fully removed'} locked={busy} onClose={() => onClose(true)}>
        {busy && <progress max={users.length} value={done.length} aria-label="Finished" />}
        <p role="status">{done.length} of {users.length} finished{busy && '. A big profile can take several minutes. Keep this window open.'}</p>
        {error && <p className="note warn" role="alert">{error}</p>}
        <Problems title="Not fully removed" list={done.filter((o) => o.status !== 'cleaned').map((o) => ({ name: nameOf(o.id), why: o.reason }))} />
        {!busy && <div className="act"><button className="go" onClick={() => onClose(true)}>Close</button></div>}
      </Dialog>
    )
  }
  return (
    <Dialog title={`Remove ${users.length === 1 ? users[0].name : `${users.length} users`} from this PC?`} onClose={() => onClose(false)}>
      <p>This deletes for good everything in their folders, including files that were never copied anywhere else. Copy what the business needs first.</p>
      <ul className="list" tabIndex={0}>
        {users.map((u) => {
          const s = sizes[u.sid]
          return (
            <li className="row two" key={u.sid}>
              <div>
                <b>{u.name}</b>
                <span className="meta">{!s ? 'Not measured, so check their folder first' : s.personal.length ? s.personal.map(([n, b]) => `${n} ${size(b)}`).join(' · ') : 'Only settings and app data found'}{s && s.unreadable > 0 && `. ${s.unreadable.toLocaleString()} item${s.unreadable === 1 ? '' : 's'} couldn’t be read, so check their folder first`}</span>
                <span className="path">{u.folder}</span>
              </div>
              <span className="num">{s ? size(s.bytes) : ''}</span>
            </li>
          )
        })}
      </ul>
      {local.length > 0 && <label className="check"><input type="checkbox" checked={accounts} onChange={(e) => setAccounts(e.target.checked)} /><span>Also delete {local.length === 1 ? `${local[0].name}’s account` : `their ${local.length} local accounts`}, so they can’t sign in here again</span></label>}
      {kept.map((u) => <p key={u.sid} className="note">{u.name}’s account stays. {u.keepAccount}.</p>)}
      {work.length > 0 && <p className="note">{work.length === users.length ? 'Work accounts stay' : `${work.map((u) => u.name).join(', ')}: work accounts stay`} with your company. If they sign in here again, they start fresh. To stop that, turn the account off there.</p>}
      <form id="confirm" className="form" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label><span>Type this PC’s name, <b>{computer}</b>, to go on</span>
          <input autoFocus autoComplete="off" spellCheck={false} value={typed} onChange={(e) => setTyped(e.target.value)} />
        </label>
      </form>
      <div className="act">
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        <button className="go" form="confirm" disabled={!computer || typed.trim().toLowerCase() !== computer.toLowerCase()}>Remove for good</button>
      </div>
    </Dialog>
  )
}
