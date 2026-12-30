import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'
import { AddRule } from '../dialogs/AddRule'
import type { AllRules, Builtin, Rules, Safety } from '../model'
import { Named, Table, actionColumn, labelColumn, type Column } from '../parts/Table'
import { Watching, type Watched } from './Watching'
import type { Updates } from '../updates'

type TextSize = 'small' | 'medium' | 'large' | 'extra-large'
const SIZES: [TextSize, string][] = [['small', 'Small'], ['medium', 'Medium'], ['large', 'Large'], ['extra-large', 'Extra large']]

export type SettingsTab = 'general' | 'watch' | 'build' | 'caches'
export const SETTINGS_TABS: [SettingsTab, string][] = [['general', 'General'], ['watch', 'Watching'], ['build', 'Build folders'], ['caches', 'Caches']]

type Row = { id: string; tool?: string; name: string; place: string; safety: Safety; mine?: 'name' | 'folder' }
const row = (b: Builtin): Row => b

export function SettingsPage({ tab, portable, watch, setWatch, roots, setRoots, updates, servers, onChanged }: {
  tab: SettingsTab; portable: boolean; watch: Watched | null; setWatch: (w: Watched) => Promise<void>
  roots: string[]; setRoots: (r: string[]) => void; updates: Updates
  servers: { auto: boolean; choose: (on: boolean) => void }
  /** Something a scan depends on is different now. */
  onChanged: () => void
}) {
  const [rules, setRules] = useState<AllRules | null>(null)
  const [adding, setAdding] = useState(false)
  const [error, setError] = useState('')
  const [text, setText] = useState<TextSize | null>(null)
  useEffect(() => void invoke<TextSize>('text_size').then(setText, (e) => setError(String(e))), [])
  const resize = (size: TextSize) => {
    setError('')
    void invoke('set_text_size', { size }).then(() => setText(size), (e) => setError(String(e)))
  }
  useEffect(() => void invoke<AllRules>('rules').then(setRules, (e) => setError(String(e))), [])
  // Each change starts from what the one before it saved, however quickly they follow.
  const saved = useRef<Promise<AllRules | null>>(Promise.resolve(null))
  const change = (edit: (r: Rules) => Rules) => {
    if (!rules) return Promise.resolve()
    setError('')
    const next = saved.current.then(async (last) => {
      const { builtin: _, ...now } = last ?? rules
      try {
        const done = await invoke<AllRules>('set_rules', { rules: edit(now) })
        setRules(done)
        onChanged()
        return done
      } catch (e) {
        setError(String(e))
        return last
      }
    })
    saved.current = next
    return next.then(() => {})
  }
  const addRoot = async () => {
    const p = await invoke<string | null>('pick_folder')
    if (p && !roots.includes(p)) setRoots([...roots, p])
  }
  const oops = error && <p className="note warn" role="alert">{error}</p>
  if (tab === 'general') {
    return (
      <div className="help">
        {oops}
        <h2>Text size</h2>
        <div className="sizes">
          <div className="tabs" role="group" aria-label="Text size">
            {SIZES.map(([size, name]) => <button key={size} aria-pressed={text === size} onClick={() => resize(size)}>{name}</button>)}
          </div>
          <span className="dim">Changes everything in Moult’s windows.</span>
        </div>
        <h2 className="group">Project folders</h2>
        <p>Moult searches these, and everything inside them, for build folders and Git repositories.</p>
        <div>
          {roots.map((r) => <div className="row two" key={r}><code>{r}</code><button aria-label={`Remove ${r}`} onClick={() => setRoots(roots.filter((x) => x !== r))}>Remove</button></div>)}
          {!roots.length && <p className="dim">No folders yet.</p>}
        </div>
        <button className="start" onClick={addRoot}>Add a folder…</button>
        <h2 className="group">When Moult starts</h2>
        <label className="check"><input type="checkbox" checked={updates.auto} onChange={(e) => void updates.choose(e.target.checked)} />Look for a newer version</label>
        <label className="check"><input type="checkbox" checked={servers.auto} onChange={(e) => servers.choose(e.target.checked)} />Connect to my servers, to show their disks on the dashboard</label>
      </div>
    )
  }
  if (tab === 'watch') return watch && <Watching watch={watch} save={setWatch} portable={portable} />
  if (!rules) return oops || <p className="note">Opening your settings…</p>

  const cache = tab === 'caches'
  const mine: Row[] = cache ? [] : [
    ...rules.names.map((n): Row => ({ id: `name/${n.dir}/${n.beside}`, name: n.dir, place: n.beside ?? '', safety: n.safety, mine: 'name' })),
    ...rules.folders.map((f): Row => ({ id: f.path, name: f.path.split('\\').pop()!, place: f.path, safety: f.safety, mine: 'folder' })),
  ]
  const remove = (r: Row) => change((now) => r.mine === 'name'
    ? { ...now, names: now.names.filter((n) => `name/${n.dir}/${n.beside}` !== r.id) }
    : { ...now, folders: now.folders.filter((f) => f.path !== r.id) })
  const name: Column<Row> = {
    title: 'Name', sort: (r) => r.name.toLowerCase(),
    cell: (r) => cache || r.mine === 'folder' ? <Named name={r.name} path={r.place} /> : <Named name={r.name} notes={[r.place ? `Next to ${r.place.replaceAll('/', '')}` : 'In any project folder']} />,
  }
  const label = labelColumn<Row>((r) => r.safety)
  const built = rules.builtin.filter((b) => b.cache === cache).map(row)
  const off = new Set(rules.off)
  return (
    <div>
      {oops}
      {!cache && (
        <section>
          <div className="top"><h2>Added by you</h2><button onClick={() => setAdding(true)}>Add a folder…</button></div>
          {mine.length > 0
            ? <Table label="Added by you" rows={mine} id={(r) => r.id} columns={[name, label, actionColumn<Row>((r) => <button aria-label={`Remove ${r.name}`} onClick={() => void remove(r)}>Remove</button>)]} />
            : <p className="note group">If Moult misses one of your build folders, add it here. You can also right-click it in Folders.</p>}
        </section>
      )}
      <section className={cache ? undefined : 'group'}>
        <header><h2>Built in</h2></header>
        <p className="dim">{cache ? 'Untick a cache to leave it out of scans and cleaning.' : 'Untick one to leave those folders out of scans and cleaning.'}</p>
        <Table label="Built in" rows={built} id={(r) => r.id} columns={cache ? [name, label] : [name, { title: 'For', width: 160, sort: (r) => r.tool ?? '', cell: (r) => r.tool }, label]} check={{
          verb: 'Look for', name: (r) => r.name, on: (r) => !off.has(r.id), locked: () => undefined,
          set: (rows, on) => void change((now) => {
            const ids = new Set(rows.map((r) => r.id))
            const rest = now.off.filter((o) => !ids.has(o))
            return { ...now, off: on ? rest : [...rest, ...ids] }
          }),
        }} />
      </section>
      {adding && <AddRule onClose={(r) => { setAdding(false); if (r) { setRules(r); onChanged() } }} />}
    </div>
  )
}
