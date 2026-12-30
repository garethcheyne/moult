import { Channel, invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { byHand, canAdd, counted, easy, groups, size, total, type Docker, type Item, type Outcome } from './model'
import { Dialog, Key, ListRow, type Ctx } from './ui'

type Props = { docker: Docker | null; items: Item[]; onRemoved: (i: Item) => void; onCompacted: () => void } & Ctx

export function DockerView({ docker, items, onRemoved, onCompacted, selected, toggleItems, busy }: Props) {
  const [removing, setRemoving] = useState<Item | null>(null)
  const [compacting, setCompacting] = useState(false)
  if (!docker) return <p className="note">Asking Docker what it’s using…</p>
  if (docker.state === 'notInstalled') return <p className="note">Docker isn’t installed on this PC.</p>
  if (docker.state === 'notRunning') {
    return (
      <p className="note">
        Docker isn’t running. Start it, then scan again to see what’s inside.
        {docker.diskBytes !== null && ` Its virtual disk takes up ${size(docker.diskBytes)}.`}
      </p>
    )
  }
  const trapped = items.find((i) => i.safety === 'compact')
  const compact = <button className="go" disabled={busy} onClick={() => setCompacting(true)}>Compact…</button>
  return (
    <div>
      <div className="top">
        <h2>{trapped ? `Docker is holding ${size(trapped.bytes)} it isn’t using` : `Docker is using ${size(total(items))}`}</h2>
        {trapped && compact}
      </div>
      <div className="bar" aria-hidden="true">
        {[...items].sort((a, b) => b.bytes - a.bytes).map((i) => <i key={i.id} style={{ flexGrow: counted(i), background: `var(--${i.safety})` }} />)}
      </div>
      <Key kinds={['compact', 'rebuild', 'data', 'keep']} />
      {trapped && docker.diskBytes !== null && docker.usedBytes !== null && (
        <p className="note group">
          The virtual disk takes up {size(docker.diskBytes)}, but holds {size(docker.usedBytes)}. It doesn’t shrink by itself.
          Remove what you don’t need first, then compact once: Docker stops while that runs.
        </p>
      )}
      {!docker.diskPath && <p className="note group">This Docker engine isn’t Docker Desktop on this PC, so these sizes aren’t part of any drive here.</p>}
      {groups(items.filter((i) => i !== trapped)).map((g) => {
        const can = g.items.filter((i) => easy(i) && canAdd(i))
        const all = can.length > 0 && can.every((i) => selected.has(i.id))
        return (
          <section className="group" key={g.id}>
            <header>
              <h2>{g.name} <span className="dim">{size(g.bytes)}</span></h2>
              {can.length > 1 && <button onClick={() => toggleItems(can)}>{all ? 'Unselect all' : `Select all that can go, ${size(total(can))}`}</button>}
            </header>
            {[...g.items].sort((a, b) => b.bytes - a.bytes).map((i) => (
              <ListRow key={i.id} name={i.name} kind={i.safety} bytes={i.bytes} facts={[i.note]}
                check={{ on: selected.has(i.id), locked: !canAdd(i), set: () => toggleItems([i]) }}
                action={byHand(i) && <button disabled={busy} aria-label={`Remove ${i.name}`} onClick={() => setRemoving(i)}>Remove…</button>} />
            ))}
          </section>
        )
      })}
      {removing && (
        <RemoveOne item={removing} onClose={(gone) => {
          setRemoving(null)
          if (gone) onRemoved(removing)
        }} />
      )}
      {compacting && trapped && (
        <Compact bytes={trapped.bytes} onClose={(done) => {
          setCompacting(false)
          if (done) onCompacted()
        }} />
      )}
    </div>
  )
}

function RemoveOne({ item, onClose }: { item: Item; onClose: (removed: boolean) => void }) {
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const volume = item.group === 'Unused volumes'
  const go = async () => {
    setBusy(true)
    try {
      const o = await invoke<Outcome>('docker_remove', { id: item.id })
      if (o.status === 'cleaned') return onClose(true)
      setError(o.reason ?? 'It wasn’t removed')
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  return (
    <Dialog title={`Remove ${item.name}?`} locked={busy} onClose={() => onClose(false)}>
      <p><b>{size(item.bytes)}</b> {volume ? 'volume that no container uses' : 'image that no container uses'}</p>
      <code>Runs {item.command}</code>
      {error && <p className="note warn" role="alert">{error}</p>}
      <label className="check">
        <input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />
        {volume ? 'I don’t need this data, and I know it can’t be restored' : 'I can pull or build this image again if I need it'}
      </label>
      <div className="act">
        <button className="plain" disabled={busy} onClick={() => onClose(false)}>Cancel</button>
        <button className="go" disabled={busy || !sure} onClick={go}>{busy ? 'Removing…' : 'Remove for good'}</button>
      </div>
    </Dialog>
  )
}

type Plan = { containers: string[]; systems: string[] }
type Step = { step: 'trimming' | 'stopping' | 'starting' } | { step: 'compacting'; part: number }
type Done = { freed: number; warning: string | null }
const STEPS = [['trimming', 'Mark the unused space'], ['stopping', 'Stop Docker Desktop'], ['compacting', 'Compact its disk'], ['starting', 'Start Docker Desktop again']] as const

/** Says what will stop, then does the whole compact in one go. */
function Compact({ bytes, onClose }: { bytes: number; onClose: (done: boolean) => void }) {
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
      setDone(await invoke<Done>('compact', { agreed: plan!.systems, channel }))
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
      <p>This gives up to <b>{size(bytes)}</b> back to Windows. It keeps every image, volume and container.</p>
      {plan ? (
        <>
          <p>Docker Desktop stops while it runs, then starts again.{plan.containers.length > 0 && ` ${plan.containers.length} running container${plan.containers.length === 1 ? '' : 's'} will stop and be started again:`}</p>
          {plan.containers.length > 0 && <div className="list short" tabIndex={0}><code>{plan.containers.join(', ')}</code></div>}
          {plan.systems.length > 0 && <p className="note warn">This also shuts down {plan.systems.join(', ')} in WSL, and won’t start {plan.systems.length === 1 ? 'it' : 'them'} again. Save your work there first.</p>}
          <label className="check"><input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />Nothing I need right now depends on these</label>
        </>
      ) : <p className="dim">Checking what is running…</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        <button className="go" disabled={!plan || !sure} onClick={go}>Stop Docker and compact</button>
      </div>
    </Dialog>
  )
}
