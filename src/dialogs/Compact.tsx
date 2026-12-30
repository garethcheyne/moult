import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useEffect, useState } from 'react'
import { size } from '../model'
import { Dialog } from '../parts/ui'

type Plan = { containers: string[]; lost: string[]; systems: string[] }
type Step = { step: 'trimming' | 'stopping' | 'starting' } | { step: 'compacting'; part: number }
type Done = { freed: number; warning: string | null }
const STEPS = [['trimming', 'Mark the unused space'], ['stopping', 'Stop Docker Desktop'], ['compacting', 'Compact its disk'], ['starting', 'Start Docker Desktop again']] as const

/** Says what will stop, then does the whole compact in one go. */
export function Compact({ bytes, onClose }: { bytes: number; onClose: (done: boolean) => void }) {
  const [plan, setPlan] = useState<Plan | null>(null)
  const [sure, setSure] = useState(false)
  const [now, setNow] = useState<Step | null>(null)
  const [done, setDone] = useState<Done | null>(null)
  const [error, setError] = useState('')
  useEffect(() => {
    invoke<Plan>('compact_plan').then(setPlan, (e) => setError(String(e)))
  }, [])
  const go = async () => {
    const channel = new Channel<Step>()
    channel.onmessage = setNow
    setNow({ step: 'trimming' })
    try {
      setDone(await invoke<Done>('compact', { agreed: plan!.systems, lost: plan!.lost, channel }))
    } catch (e) {
      setError(String(e))
    }
    setNow(null)
  }
  if (done || error) {
    return (
      <Dialog title={done ? `Docker gave back ${size(done.freed)}` : 'Docker’s disk wasn’t compacted'} onClose={() => onClose(true)}>
        {done && !done.warning && <p>Docker is running again, with the containers that were running before.</p>}
        {(error || done?.warning) && <p className="note warn" role="alert">{error || done?.warning}</p>}
        <div className="act"><button className="go" onClick={() => onClose(true)}>Close and scan again</button></div>
      </Dialog>
    )
  }
  if (now) {
    const at = STEPS.findIndex(([s]) => s === now.step)
    return (
      <Dialog title="Compacting Docker’s disk…" locked onClose={() => {}}>
        <ol className="steps">
          {STEPS.map(([s, text], i) => <li key={s} className={i < at ? 'past' : i === at ? 'now' : ''} aria-current={i === at ? 'step' : undefined}>{text}</li>)}
        </ol>
        {now.step === 'compacting' ? <progress max={1} value={now.part} aria-label="Compacting" /> : <progress aria-label="Working" />}
        <p className="note">Leave Moult open and the PC on. Docker starts again even if the compact fails.</p>
      </Dialog>
    )
  }
  return (
    <Dialog title="Compact Docker’s disk?" onClose={() => onClose(false)}>
      <p>This gives up to <b>{size(bytes)}</b> back to Windows. {plan?.lost.length ? 'It keeps your images and every other container and volume.' : 'It keeps every image, volume and container.'}</p>
      {plan ? (
        <>
          <p>Docker Desktop stops while it runs, then starts again.{plan.containers.length > 0 && ` ${plan.containers.length} running container${plan.containers.length === 1 ? '' : 's'} will stop and be started again:`}</p>
          {plan.containers.length > 0 && <div className="list short" tabIndex={0}><code>{plan.containers.join(', ')}</code></div>}
          {plan.lost.length > 0 && <p className="note warn"><b>{plan.lost.join(', ')} will be deleted.</b> {plan.lost.length === 1 ? 'It was' : 'They were'} started with --rm, so Docker removes {plan.lost.length === 1 ? 'it' : 'them'} when {plan.lost.length === 1 ? 'it stops' : 'they stop'}, with any unnamed volumes. Copy out what you need first.</p>}
          {plan.systems.length > 0 && <p className="note warn">This also shuts down {plan.systems.join(', ')} in WSL, and won’t start {plan.systems.length === 1 ? 'it' : 'them'} again. Save your work there first.</p>}
          <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />{plan.lost.length > 0 ? 'I’ve kept what I need from these, and nothing depends on them right now' : 'Nothing I need right now depends on these'}</label>
        </>
      ) : <p className="dim">Checking what is running…</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        <button className="go" disabled={!plan || !sure} onClick={go}>Stop Docker and compact</button>
      </div>
    </Dialog>
  )
}
