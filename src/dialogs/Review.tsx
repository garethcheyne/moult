import { Channel } from '@tauri-apps/api/core'
import { invoke } from '../issues'
import { useState } from 'react'
import { LABEL, size, type Item, type Outcome } from '../model'
import { Dialog, Dot, Gains, Problems } from '../parts/ui'

/** Lists what is about to be cleaned, then cleans it. */
export function Review({ items: chosen, from, onClose }: { items: Item[]; from: string; onClose: (cleaned: boolean) => void }) {
  // Fixed when the dialog opens, so what you confirm is what gets cleaned.
  const [items] = useState(() => [...chosen].sort((a, b) => b.bytes - a.bytes))
  const [copied, setCopied] = useState('')
  const [step, setStep] = useState<'review' | 'cleaning' | 'done'>('review')
  const [done, setDone] = useState<Outcome[]>([])
  const [error, setError] = useState('')
  const copy = () =>
    navigator.clipboard.writeText(items.map((i) => `${size(i.bytes)}\t${LABEL[i.safety]}\t${i.command ?? i.path ?? i.name}`).join('\n'))
      .then(() => setCopied('Copied'), () => setCopied('Couldn’t copy'))
  const clean = async () => {
    setStep('cleaning')
    const channel = new Channel<Outcome>()
    channel.onmessage = (o) => setDone((d) => [...d, o])
    try {
      await invoke('clean', { ids: items.map((i) => i.id), channel })
    } catch (e) {
      setError(String(e))
    }
    setStep('done')
  }
  const inDocker = new Set(items.filter((i) => i.area === 'docker').map((i) => i.id))
  const sum = (docker: boolean) => done.filter((o) => inDocker.has(o.id) === docker).reduce((n, o) => n + o.freed, 0)
  const freed = sum(false)
  const hidden = sum(true)
  const problems = done.filter((o) => o.status !== 'cleaned')
  const name = (id: string) => {
    const i = items.find((x) => x.id === id)
    return i ? `${i.group}: ${i.name}` : id
  }
  if (step !== 'review') {
    const busy = step === 'cleaning'
    return (
      <Dialog title={busy ? 'Cleaning…' : freed || !hidden ? `Freed ${size(freed)}` : 'Finished'} locked={busy} onClose={() => onClose(true)}>
        <progress max={items.length} value={done.length} aria-label="Items finished" />
        <p role="status">{done.length} of {items.length} items finished{busy && `, ${size(freed)} freed so far`}</p>
        {error && <p className="note" role="alert">{error}</p>}
        {!busy && hidden > 0 && <p className="note">{size(hidden)} was removed inside Docker. Compact its disk on the Docker page to get that back in Windows.</p>}
        <Problems title="Not fully cleaned" list={problems.map((o) => ({ name: name(o.id), why: o.reason }))} />
        <div className="act">
          {busy
            ? <button onClick={() => invoke('cancel_clean')}>Stop after the current items</button>
            : <button className="go" onClick={() => onClose(true)}>Close and scan again</button>}
        </div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Clean ${items.length} item${items.length === 1 ? '' : 's'} from ${from}?`} onClose={() => onClose(false)}>
      <Gains items={items} suffix="would be freed" />
      <div className="list" tabIndex={0}>
        {items.map((i) => (
          <div className="row two" key={i.id}>
            <div>
              <b>{i.group}: {i.name}</b>
              <span className="meta"><Dot kind={i.safety} />{LABEL[i.safety]}. {i.note}</span>
              <code>{i.clean.startsWith('command') ? `Runs ${i.command}` : i.path}</code>
            </div>
            <span className="num">{size(i.bytes)}</span>
          </div>
        ))}
      </div>
      <p className="note">This deletes for good, not to the Recycle Bin. Close dev servers and builds first: folders in use are skipped.</p>
      <div className="act">
        <button className="plain" onClick={copy}>{copied || 'Copy list'}</button>
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        <button className="go" onClick={clean}>Delete for good</button>
      </div>
    </Dialog>
  )
}
