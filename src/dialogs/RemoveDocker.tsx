import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { size, type Item, type Outcome } from '../model'
import { Dialog } from '../parts/ui'

/** Confirms removing one image or volume. */
export function RemoveDocker({ item, onClose }: { item: Item; onClose: (removed: boolean) => void }) {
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
