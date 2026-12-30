import { invoke } from '@tauri-apps/api/core'
import { useRef, useState } from 'react'
import type { Repo } from '../model'
import { HostIcon } from '../parts/HostIcon'
import { Dialog, Problems } from '../parts/ui'

/** Says which branches go where, then pushes them one repository at a time. */
export function PushMany({ repos, onClose, onDone }: { repos: Repo[]; onClose: () => void; onDone: (r: Repo) => void }) {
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
        <Problems title="Not pushed" list={failed} />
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
