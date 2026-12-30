import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import { LABEL, size, type Outcome } from '../model'
import type { Target } from '../parts/Menu'
import { Dialog, Dot, Problems } from '../parts/ui'

/** Confirms removing one file or folder that the user picked, then does it. */
export function Remove({ target, forGood, onClose }: { target: Target; forGood: boolean; onClose: (removed: boolean) => void }) {
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const [blocked, setBlocked] = useState<string | null>(null)
  const [result, setResult] = useState<Outcome | null>(null)
  useEffect(() => {
    invoke('can_remove', { path: target.path }).catch((e) => setBlocked(String(e)))
  }, [target.path])
  const go = async () => {
    setBusy(true)
    try {
      const o = await invoke<Outcome>(target.repo ? 'remove_repo' : 'remove', { path: target.path, forGood, seen: target.repo })
      if (o.status === 'cleaned') return onClose(true)
      setResult(o)
    } catch (e) {
      setBlocked(String(e))
    }
    setBusy(false)
  }
  const what = target.folder ? 'folder and everything in it' : 'file'
  if (blocked || result) {
    return (
      <Dialog title={result?.status === 'partly' ? `Only part of ${target.name} was removed` : `${target.name} wasn’t removed`} onClose={() => onClose(result?.status === 'partly')}>
        <p>{blocked ?? result?.reason}</p>
        <div className="act"><button className="go" onClick={() => onClose(result?.status === 'partly')}>Close</button></div>
      </Dialog>
    )
  }
  return (
    <Dialog title={forGood ? `Delete ${target.name} for good?` : `Move ${target.name} to the Recycle Bin?`} locked={busy} onClose={() => onClose(false)}>
      <p><b>{size(target.bytes)}</b> {target.folder ? 'folder' : 'file'}{target.item && `. ${LABEL[target.item.safety]}: ${target.item.note}`}</p>
      <code>{target.path}</code>
      {!!target.risks?.length && <div className="note warn"><b>Only on this PC</b>{target.risks.map((r) => <p key={r}>{r}</p>)}</div>}
      {!!target.repo?.length && <Local list={target.repo} />}
      {forGood
        ? <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />I don’t need this {what}, and I know it can’t be restored</label>
        : <p className="note">You can restore it from the Recycle Bin. The space isn’t free until the bin is emptied.</p>}
      <div className="act">
        <button className="plain" disabled={busy} onClick={() => onClose(false)}>Cancel</button>
        <button className="go" disabled={busy || (forGood && !sure)} onClick={go}>{busy ? 'Removing…' : forGood ? 'Delete for good' : 'Move to Recycle Bin'}</button>
      </div>
    </Dialog>
  )
}

/** Names every file that a clone wouldn’t bring back. */
const Local = ({ list }: { list: string[] }) => <span className="meta"><Dot kind="data" />Only on this PC: {list.join(', ')}</span>

/** Confirms removing several files, then removes them one by one. */
export function RemoveMany({ targets, forGood, onClose }: { targets: Target[]; forGood: boolean; onClose: (removed: string[]) => void }) {
  const [sure, setSure] = useState(false)
  const [step, setStep] = useState<'ask' | 'busy' | 'done'>('ask')
  const [gone, setGone] = useState<Target[]>([])
  const [failed, setFailed] = useState<{ target: Target; why: string }[]>([])
  const stop = useRef(false)
  const go = async () => {
    setStep('busy')
    for (const target of targets) {
      if (stop.current) break
      try {
        const o = await invoke<Outcome>(target.repo ? 'remove_repo' : 'remove', { path: target.path, forGood, seen: target.repo })
        if (o.status === 'cleaned') setGone((g) => [...g, target])
        else setFailed((f) => [...f, { target, why: o.reason ?? 'It wasn’t removed' }])
      } catch (e) {
        setFailed((f) => [...f, { target, why: String(e) }])
      }
    }
    setStep('done')
  }
  const sum = (list: Target[]) => size(list.reduce((n, t) => n + t.bytes, 0))
  const [one, more] = targets.some((t) => t.repo) ? ['repository', 'repositories'] : ['file', 'files']
  const count = (n: number) => `${n} ${n === 1 ? one : more}`
  const close = () => onClose(gone.map((t) => t.path))
  if (step !== 'ask') {
    const busy = step === 'busy'
    const done = gone.length + failed.length
    return (
      <Dialog title={busy ? 'Removing…' : `${forGood ? 'Deleted' : 'Recycled'} ${count(gone.length)}, ${sum(gone)}`} locked={busy} onClose={close}>
        {busy && <progress max={targets.length} value={done} aria-label="Finished" />}
        <p role="status">{done} of {targets.length} finished{!busy && done < targets.length && '. You stopped before the rest'}</p>
        {!busy && !forGood && gone.length > 0 && <p className="note">The space isn’t free until the Recycle Bin is emptied.</p>}
        <Problems title="Not removed" list={failed.map((f) => ({ name: f.target.name, why: f.why }))} />
        <div className="act">{busy ? <button onClick={() => (stop.current = true)}>Stop</button> : <button className="go" onClick={close}>Close</button>}</div>
      </Dialog>
    )
  }
  return (
    <Dialog title={forGood ? `Delete ${count(targets.length)} for good?` : `Move ${count(targets.length)} to the Recycle Bin?`} onClose={() => onClose([])}>
      <p><b>{sum(targets)}</b> in total</p>
      <div className="list" tabIndex={0}>
        {targets.map((t) => <div className="row two" key={t.path}><div><b>{t.name}</b>{t.repo && t.repo.length > 0 && <Local list={t.repo} />}<br /><code>{t.path}</code></div><span className="num">{size(t.bytes)}</span></div>)}
      </div>
      {forGood
        ? <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />I’ve checked this list, and I know these can’t be restored</label>
        : <p className="note">You can restore them from the Recycle Bin. The space isn’t free until the bin is emptied. Windows may ask about files too big for the bin.</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose([])}>Cancel</button>
        <button className="go" disabled={forGood && !sure} onClick={go}>{forGood ? 'Delete for good' : 'Move to Recycle Bin'}</button>
      </div>
    </Dialog>
  )
}
