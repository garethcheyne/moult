import { useState } from 'react'
import type { Limit, Watch } from '../model'
import { span } from './Tidy'

/** The choice about old projects is shared with their own page. */
export type Watched = Watch & { builds: boolean; months: number }
type Name = 'low' | 'fast' | 'containers' | 'disk'
const ROWS: { name: Name; title: string; about: string; choices: number[]; unit: (n: number) => string }[] = [
  { name: 'low', title: 'A drive is running low', about: 'Checked every five minutes. For small drives, a tenth of the drive if that’s less.', choices: [10, 20, 50, 100], unit: (n) => `under ${n} GB` },
  { name: 'fast', title: 'Space is going fast', about: 'This much gone within a day, such as to a runaway log or a big download.', choices: [10, 20, 50, 100], unit: (n) => `${n} GB in a day` },
  { name: 'containers', title: 'Docker containers have sat stopped', about: 'Checked once a day, only while Docker is running. Moult never starts it.', choices: [7, 14, 30, 90], unit: (n) => `after ${n} day${n === 1 ? '' : 's'}` },
  { name: 'disk', title: 'Docker’s disk can shrink', about: 'Empty space inside it that compacting would give back to Windows.', choices: [10, 20, 50, 100], unit: (n) => `${n} GB or more` },
]

/** Whether Moult stays by the clock, and what it speaks up about. */
export function Watching({ watch, save, portable }: { watch: Watched; save: (w: Watched) => Promise<void>; portable: boolean }) {
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const set = (change: Partial<Watched>) => {
    setError('')
    setBusy(true)
    void save({ ...watch, ...change }).catch((e) => setError(String(e))).finally(() => setBusy(false))
  }
  if (portable) return <p className="note">Install Moult to have it watch in the background. The portable copy can’t start with Windows, because it may move.</p>
  return (
    <div className="help">
      {error && <p className="note warn" role="alert">{error}</p>}
      <h2>In the background</h2>
      {/* Off means off: nothing of Moult starts with Windows any more. */}
      <label className="check"><input type="checkbox" checked={watch.on} disabled={busy} onChange={(e) => set({ on: e.target.checked, builds: e.target.checked })} />Start with Windows and stay by the clock</label>
      <p className="dim">Moult becomes a small icon with no window, and speaks up when something below needs you. It never deletes anything by itself. Windows may put the icon behind the ^ arrow; drag it out to keep it in view.</p>
      <h2 className="group">Tell me when</h2>
      <fieldset className="watching" aria-label="What to watch" disabled={!watch.on || busy}>
        {ROWS.map((r) => {
          const limit: Limit = watch[r.name]
          return (
            <div className="watch" key={r.name}>
              <label className="check"><input type="checkbox" checked={limit.on} onChange={(e) => set({ [r.name]: { ...limit, on: e.target.checked } })} />{r.title}</label>
              <select aria-label={`${r.title}: when`} value={limit.at} disabled={!limit.on} onChange={(e) => set({ [r.name]: { ...limit, at: Number(e.target.value) } })}>
                {[...new Set([...r.choices, limit.at])].sort((a, b) => a - b).map((n) => <option key={n} value={n}>{r.unit(n)}</option>)}
              </select>
              <p className="dim">{r.about}</p>
            </div>
          )
        })}
        <div className="watch">
          <label className="check"><input type="checkbox" checked={watch.builds} onChange={(e) => set({ builds: e.target.checked })} />Old projects have build folders to clear</label>
          <span>untouched for {span(watch.months)}</span>
          <p className="dim">Checked once a week while you’re away from the PC. Change how old under Old projects.</p>
        </div>
      </fieldset>
      <p className="dim">Each is mentioned at most once a week, or once a day for space going fast. Nothing shows over a full-screen game or presentation, or while Moult’s window is open.</p>
    </div>
  )
}
