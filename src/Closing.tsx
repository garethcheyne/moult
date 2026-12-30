import { invoke } from '@tauri-apps/api/core'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import { useEffect, useState } from 'react'
import { Dialog } from './parts/ui'

/** Shown when the user closes the window while Moult is in the middle of something.
    The backend sends why it can't stop, or nothing if it can. */
export function Closing() {
  const [ask, setAsk] = useState<{ why: string | null } | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    const off = getCurrentWebviewWindow().listen<string | null>('closing', (e) => setAsk({ why: e.payload }))
    return () => void off.then((f) => f())
  }, [])
  if (!ask) return null
  const stay = () => setAsk(null)
  if (ask.why) {
    return (
      <Dialog title="Moult can’t close yet" onClose={stay}>
        <p>{ask.why}</p>
        <div className="act"><button className="go" autoFocus onClick={stay}>OK</button></div>
      </Dialog>
    )
  }
  return (
    <Dialog title="Stop and close?" locked={busy} onClose={stay}>
      <p role="status">{busy ? 'Finishing what it already started, then closing…' : 'Moult is still working. It can finish what it already started, skip the rest and close.'}</p>
      <div className="act">
        <button className="plain" disabled={busy} onClick={stay}>Keep going</button>
        <button className="go" disabled={busy} onClick={() => { setBusy(true); void invoke('stop_and_close').catch(() => setBusy(false)) }}>Stop and close</button>
      </div>
    </Dialog>
  )
}
