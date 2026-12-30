import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useEffect, useState } from 'react'
import { size, type Device, type Outcome } from '../model'
import { Dialog, Problems } from '../parts/ui'

/** Something to delete on a server, as moult-clean wants it. */
export type Pick = { name: string; bytes: number } & ({ kind: 'cache' | 'path'; path: string } | { kind: 'docker' })
const idOf = (p: Pick) => (p.kind === 'docker' ? p.name : p.path)
type Step = { id: string; command: string | null; refused: string | null }

/** Shows the exact commands, asks for the server’s name, then deletes. */
export function CleanServer({ device, picks, onClose }: { device: Device; picks: Pick[]; onClose: (done: Outcome[]) => void }) {
  const [steps, setSteps] = useState<Step[] | null>(null)
  const [error, setError] = useState('')
  const [typed, setTyped] = useState('')
  const [step, setStep] = useState<'ask' | 'busy' | 'done'>('ask')
  const [stopping, setStopping] = useState(false)
  const [done, setDone] = useState<Outcome[]>([])
  useEffect(() => {
    let live = true
    invoke<Step[]>('plan_device', { id: device.id, picks }).then((s) => live && setSteps(s), (e) => live && setError(String(e)))
    return () => void (live = false)
  }, [device.id, picks])
  const can = picks.flatMap((pick, i) => (steps?.[i]?.command ? [{ pick, command: steps[i].command }] : []))
  const cannot = picks.flatMap((p, i) => (steps?.[i]?.refused ? [{ name: p.name, why: steps[i].refused }] : []))
  const go = async () => {
    setError('')
    setStep('busy')
    const channel = new Channel<Outcome>()
    channel.onmessage = (o) => setDone((d) => [...d, o])
    try {
      await invoke('clean_device', { id: device.id, typed, list: can.map((c) => ({ ...c, bytes: c.pick.bytes })), channel })
    } catch (e) {
      setError(String(e))
    }
    setStep('done')
  }
  const nameFor = (id: string) => picks.find((p) => idOf(p) === id)?.name ?? id
  const freed = size(done.reduce((n, o) => n + o.freed, 0))
  if (step !== 'ask') {
    const busy = step === 'busy'
    const gone = done.filter((o) => o.status === 'cleaned').length
    return (
      <Dialog title={busy ? `Deleting on ${device.name}…` : gone ? `Freed ${freed} on ${device.name}` : 'Nothing was fully deleted'} locked={busy} onClose={() => onClose(done)}>
        {busy && <progress max={can.length} value={done.length} aria-label="Finished" />}
        <p role="status">{done.length} of {can.length} finished{!busy && !error && done.length < can.length && '. You stopped before the rest'}</p>
        {error && <p className="note warn" role="alert">{error}</p>}
        <Problems title="Not fully deleted" list={done.filter((o) => o.status !== 'cleaned').map((o) => ({ name: nameFor(o.id), why: o.reason }))} />
        <div className="act">{busy
          ? <button disabled={stopping} onClick={() => { setStopping(true); void invoke('cancel_clean') }}>{stopping ? 'Stopping after this one…' : 'Stop'}</button>
          : <button className="go" onClick={() => onClose(done)}>Close</button>}</div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Delete on ${device.name}?`} onClose={() => onClose([])}>
      {error
        ? <p className="note warn" role="alert">{error}</p>
        : !steps
          ? <p className="note" role="status">Checking what {device.name} is using…</p>
          : can.length > 0 && (
            <>
              <p><b>{size(can.reduce((n, c) => n + c.pick.bytes, 0))}</b>, deleted for good. Servers have no Recycle Bin. Moult runs exactly this:</p>
              <ul className="list" tabIndex={0}>
                {can.map(({ pick, command }) => <li className="row two" key={idOf(pick)}><div><b>{pick.name}</b><br /><code>{command}</code></div><span className="num">{size(pick.bytes)}</span></li>)}
              </ul>
            </>
          )}
      <Problems title="Moult won’t delete" list={cannot} />
      {can.length > 0 && (
        <form id="confirm" className="form" onSubmit={(e) => { e.preventDefault(); void go() }}>
          <label><span>Type <b>{device.name}</b> to go on</span>
            <input autoFocus autoComplete="off" spellCheck={false} value={typed} onChange={(e) => setTyped(e.target.value)} />
          </label>
        </form>
      )}
      <div className="act">
        <button className="plain" onClick={() => onClose([])}>{can.length ? 'Cancel' : 'Close'}</button>
        {can.length > 0 && <button className="go" form="confirm" disabled={typed.trim() !== device.name.trim()}>Delete for good</button>}
      </div>
    </Dialog>
  )
}

/** Turns cleaning on for one server. */
export function AllowCleaning({ device, onClose }: { device: Device; onClose: (d?: Device) => void }) {
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const go = async () => {
    setBusy(true)
    try {
      return onClose(await invoke<Device>('allow_cleaning', { id: device.id, on: true }))
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  return (
    <Dialog title={`Allow cleaning on ${device.name}?`} locked={busy} onClose={() => onClose()}>
      <p>You can then delete known caches, and files and folders you pick. Nothing is deleted now.</p>
      <p>Before anything goes, Moult shows the exact commands and asks you to type the server’s name. It refuses system folders, databases, container storage, keys, and anything a program has open. It can only see every program if it signs in as an administrator.</p>
      <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />I know deleting on a server can’t be undone</label>
      {error && <p className="note warn" role="alert">{error}</p>}
      <div className="act">
        <button className="plain" disabled={busy} onClick={() => onClose()}>Cancel</button>
        <button className="go" disabled={busy || !sure} onClick={go}>{busy ? 'Checking the server…' : 'Allow cleaning'}</button>
      </div>
    </Dialog>
  )
}
