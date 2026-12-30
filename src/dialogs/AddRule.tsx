import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { LABEL, type AllRules, type Rules, type Safety } from '../model'
import { Dialog } from '../parts/ui'

const BACK: [Safety, string][] = [['rebuild', 'The next build makes it again'], ['download', 'It has to be downloaded again']]

/** Adds a folder’s name, or one folder, to what counts as build output. */
export function AddRule({ path: given, onClose }: { path?: string; onClose: (r?: AllRules) => void }) {
  const [one, setOne] = useState(!!given)
  const [path, setPath] = useState(given ?? '')
  const [dir, setDir] = useState('')
  const [beside, setBeside] = useState('')
  const [safety, setSafety] = useState<Safety>('rebuild')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const pick = async () => {
    const p = await invoke<string | null>('pick_folder')
    if (p) setPath(p)
  }
  const save = async () => {
    setError('')
    setBusy(true)
    try {
      const { builtin: _, ...now } = await invoke<AllRules>('rules')
      const rules: Rules = one
        ? { ...now, folders: [...now.folders, { path, safety }] }
        : { ...now, names: [...now.names, { dir, beside: beside || null, safety }] }
      return onClose(await invoke<AllRules>('set_rules', { rules }))
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  return (
    <Dialog title="Treat a folder as build output" locked={busy} onClose={() => onClose()}>
      <form className="form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        {!given && (
          <div className="tabs">
            <button type="button" aria-pressed={!one} onClick={() => setOne(false)}>Every folder with a name</button>
            <button type="button" aria-pressed={one} onClick={() => setOne(true)}>One folder</button>
          </div>
        )}
        {one
          ? <>
            <div className="row two"><code>{path || 'No folder chosen'}</code>{!given && <button type="button" onClick={pick}>Choose…</button>}</div>
            <p className="dim">Only add a folder you can make again. If Git holds any of its files, it stays “Check first”.</p>
          </>
          : <>
            <label><span>Folder name</span><input autoFocus spellCheck={false} placeholder="storybook-static" value={dir} onChange={(e) => setDir(e.target.value)} /></label>
            <label><span>Only next to this file <small className="dim">(optional)</small></span><input spellCheck={false} placeholder="package.json or *.csproj" value={beside} onChange={(e) => setBeside(e.target.value)} /></label>
            <p className="dim">Moult looks for it inside your project folders. Git must ignore it, or it stays “Check first”.</p>
          </>}
        <fieldset>
          <legend>How does it come back?</legend>
          {BACK.map(([k, text]) => <label className="check" key={k}><input type="radio" name="back" checked={safety === k} onChange={() => setSafety(k)} />{text} <small className="dim">{LABEL[k]}</small></label>)}
        </fieldset>
        {error && <p className="note warn" role="alert">{error}</p>}
        <div className="act">
          <button type="button" className="plain" disabled={busy} onClick={() => onClose()}>Cancel</button>
          <button className="go" disabled={busy || !(one ? path : dir.trim())}>{busy ? 'Checking…' : 'Add'}</button>
        </div>
      </form>
    </Dialog>
  )
}
