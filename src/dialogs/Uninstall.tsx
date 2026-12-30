import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { size, type Owned } from '../model'
import { Dialog } from '../parts/ui'

/** Shows everything an app keeps on the drive, then opens its own uninstaller. */
export function Uninstall({ app, folders, onClose }: { app: Owned; folders: Owned[]; onClose: (scan: boolean) => void }) {
  const [sizes, setSizes] = useState<number[]>([])
  const [state, setState] = useState<'ask' | 'uninstaller' | 'settings' | 'refused'>('ask')
  const [error, setError] = useState('')
  useEffect(() => {
    invoke<number[]>('sizes', { paths: folders.map((f) => f.path) }).then(setSizes, (e) => setError(String(e)))
  }, [folders])
  const rows = folders.map((f, i) => ({ ...f, bytes: sizes[i] ?? 0 })).sort((a, b) => b.bytes - a.bytes)
  const go = () => invoke<typeof state>('uninstall', { id: app.id }).then(setState, (e) => setError(String(e)))
  const settings = () => invoke('open_apps_settings').then(() => setState('settings'), (e) => setError(String(e)))
  if (state === 'uninstaller' || state === 'settings') {
    return (
      <Dialog title={state === 'settings' ? `Find ${app.app} in Windows Settings` : `Finish in ${app.app}’s uninstaller`} onClose={() => onClose(false)}>
        <p>{state === 'settings' ? 'The list of installed apps is open. Uninstall it there.' : 'It has opened in its own window.'} When it’s done, scan again to see what is left. Any folders it leaves behind can be deleted with a right-click.</p>
        <div className="act">
          <button className="plain" onClick={() => onClose(false)}>Close</button>
          <button className="go" onClick={() => onClose(true)}>Scan again</button>
        </div>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Uninstall ${app.app}?`} onClose={() => onClose(false)}>
      <p><b>{size(rows.reduce((n, r) => n + r.bytes, 0))}</b> in {rows.length} folder{rows.length === 1 ? '' : 's'}</p>
      <div className="list" tabIndex={0}>
        {rows.map((r) => (
          <div className="row two" key={r.path}>
            <div><b>{r.program ? 'The app' : 'Its data'}</b><br /><code>{r.path}</code></div>
            <span className="num">{size(r.bytes)}</span>
          </div>
        ))}
      </div>
      {app.app === 'Docker Desktop' && <p className="note warn">Uninstalling Docker Desktop also deletes every image, container and volume, including databases.</p>}
      <p className="note">This opens the app’s own uninstaller. Many leave their data behind, and some delete it, so save anything you need first.</p>
      {state === 'refused' && <p role="alert">Windows didn’t get permission, so nothing was uninstalled.</p>}
      {error && <p role="alert">{error}</p>}
      <div className="act">
        <button className="plain" onClick={() => onClose(false)}>Cancel</button>
        {error && <button onClick={settings}>Open Windows Settings</button>}
        <button className="go" onClick={go}>Open uninstaller</button>
      </div>
    </Dialog>
  )
}
