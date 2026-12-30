import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { size, type Kind, type Memory } from '../model'
import { Named, Table, actionColumn, labelColumn, sizeColumn } from '../parts/Table'
import { Dialog } from '../parts/ui'

const SLIM = 4 * 2 ** 30
type Row = { name: string; kind: Kind; bytes: number; notes: (string | false)[]; action: ReactNode }
type Change = { title: string; text: string[]; button: string; command: string; args: object; done: string }

/** Space Windows sets aside for itself, and the safe ways to shrink it. */
export function WindowsPage({ drive, version, emptyBin, busy }: { drive: string; version: number; emptyBin: () => void; busy: boolean }) {
  const [m, setMemory] = useState<Memory | null>(null)
  const [bin, setBin] = useState(0)
  const [change, setChange] = useState<Change | null>(null)
  const [error, setError] = useState('')
  const load = useCallback(() => void invoke<Memory>('memory').then(setMemory, (e) => setError(String(e))), [])
  useEffect(load, [load, version])
  useEffect(() => void invoke<number[]>('sizes', { paths: [`${drive}\\$Recycle.Bin`] }).then(([n]) => setBin(n), () => {}), [drive, version])
  if (!m) return <p className="note">{error || 'Asking Windows…'}</p>

  const slim = (on: boolean): Change => on
    ? {
        title: 'Shrink the page file?', button: 'Shrink it', command: 'slim_page_file', args: { slim: true }, done: 'Restart the PC to finish. The page file shrinks then.',
        text: [
          `It takes up ${size(m.pageBytes)}. The most it has held since the PC started is ${size(m.pagePeak)}.`,
          `It will start at ${size(SLIM)} and grow when Windows needs more, up to the ${size(m.pageBytes)} it has now. Keep that much space free if you run very heavy work.`,
          'If Windows crashes, its crash report may hold less detail. You can undo this here.',
        ],
      }
    : { title: 'Let Windows size the page file?', button: 'Let Windows manage it', command: 'slim_page_file', args: { slim: false }, done: 'Restart the PC to finish.', text: ['Windows picks the size again, as it does on a new PC.'] }
  const sleep = (on: boolean): Change => on
    ? { title: 'Turn hibernation on?', button: 'Turn on', command: 'hibernate', args: { on: true }, done: 'Hibernation is on.', text: ['Windows sets space aside again, usually less than half the size of your memory.'] }
    : {
        title: 'Turn hibernation off?', button: 'Turn off', command: 'hibernate', args: { on: false }, done: `Hibernation is off, and ${size(m.hibernateBytes)} is free.`,
        text: [
          `This frees ${size(m.hibernateBytes)} straight away. Sleep and shut down still work.`,
          'You lose Hibernate and Fast Startup, so starting the PC may take a little longer.',
          ...(m.battery ? ['This PC has a battery. Without hibernation, open work is lost if the battery runs out while it sleeps.'] : []),
        ],
      }
  const slimmed = m.sizing === 'slim'
  const waiting = slimmed && m.pageBytes > SLIM * 1.5
  const rows: Row[] = [
    {
      name: 'Page file', kind: 'keep', bytes: m.pageBytes,
      notes: [
        'Extra memory on disk',
        `holding ${size(m.pageUsed)} now, ${size(m.pagePeak)} at most since the PC started`,
        waiting ? 'may shrink when you restart' : slimmed ? 'starts small, grows if needed' : m.sizing === 'custom' && 'you or an app chose this size, so change it in Windows',
      ],
      action: m.sizing === 'custom' ? null : slimmed
        ? <button onClick={() => setChange(slim(false))}>Undo…</button>
        : m.pageBytes > SLIM && <button onClick={() => setChange(slim(true))}>Shrink…</button>,
    },
    {
      name: 'Hibernation file', kind: 'keep', bytes: m.hibernateBytes,
      notes: [m.hibernateBytes ? 'Holds what’s in memory while the PC hibernates' : 'Hibernation is off'],
      action: m.hibernateBytes ? <button onClick={() => setChange(sleep(false))}>Turn off…</button> : <button onClick={() => setChange(sleep(true))}>Turn on…</button>,
    },
    {
      name: 'Recycle Bin', kind: 'data', bytes: bin, notes: [`What you’ve deleted from ${drive}`],
      action: bin > 0 && <button disabled={busy} onClick={emptyBin}>Empty…</button>,
    },
  ]
  return (
    <div>
      <h2>Set aside by Windows, {size(m.pageBytes + m.hibernateBytes + bin)}</h2>
      <p className="note group">Never delete these files by hand. The buttons here change the Windows setting behind each one, and Windows asks for an administrator.</p>
      <Table label="Set aside by Windows" rows={rows} id={(r) => r.name} columns={[
        { title: 'Name', cell: (r) => <Named name={r.name} notes={r.notes} /> },
        labelColumn<Row>((r) => r.kind), sizeColumn<Row>((r) => r.bytes), actionColumn<Row>((r) => r.action, 120),
      ]} />
      {change && <Confirm {...change} onClose={() => { setChange(null); load() }} />}
    </div>
  )
}

function Confirm({ title, text, button, command, args, done, onClose }: Change & { onClose: () => void }) {
  const [state, setState] = useState<'ask' | 'busy' | 'done'>('ask')
  const [note, setNote] = useState('')
  const go = async () => {
    setState('busy')
    setNote('')
    try {
      if (await invoke<boolean>(command, { ...args })) return setState('done')
      setNote('Nothing changed, because Windows wasn’t given permission.')
    } catch (e) {
      setNote(String(e))
    }
    setState('ask')
  }
  if (state === 'done') return <Dialog title="Done" onClose={onClose}><p>{done}</p><div className="act"><button className="go" onClick={onClose}>Close</button></div></Dialog>
  return (
    <Dialog title={title} locked={state === 'busy'} onClose={onClose}>
      {text.map((t) => <p key={t}>{t}</p>)}
      {note && <p className="note warn" role="alert">{note}</p>}
      <div className="act">
        <button className="plain" disabled={state === 'busy'} onClick={onClose}>Cancel</button>
        <button className="go" disabled={state === 'busy'} onClick={go}>{state === 'busy' ? 'Waiting for Windows…' : button}</button>
      </div>
    </Dialog>
  )
}
