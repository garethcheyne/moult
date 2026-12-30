import { Channel, invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { shown } from '../model'
import { Dialog } from '../parts/ui'
import type { News } from '../updates'

/** Shows what's new, then installs it. Moult closes when that works. */
export function Update({ news, version, onClose }: { news: News; version: string; onClose: () => void }) {
  const [busy, setBusy] = useState(false)
  const [part, setPart] = useState(0)
  const [error, setError] = useState('')
  const go = async () => {
    setError('')
    setPart(0)
    setBusy(true)
    const channel = new Channel<number>()
    channel.onmessage = setPart
    try {
      await invoke('install_update', { channel })
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }
  return (
    <Dialog title={`Update to Moult ${shown(news.version)}`} locked={busy} onClose={onClose}>
      <p>You have {shown(version)}. Moult closes, updates and opens again. Your settings and servers stay.</p>
      {news.notes && <div className="list notes" tabIndex={0}><Notes text={news.notes} /></div>}
      {busy && <><progress value={part} aria-label="Downloaded" /><p role="status">{part < 1 ? 'Downloading…' : 'Starting the installer…'}</p></>}
      {error && <p className="note warn" role="alert">{error}</p>}
      <div className="act">
        <button className="plain" disabled={busy} onClick={onClose}>Later</button>
        <button className="go" disabled={busy} onClick={go}>{error ? 'Try again' : 'Update now'}</button>
      </div>
    </Dialog>
  )
}

/** The few kinds of line CHANGELOG.md uses. */
const Notes = ({ text }: { text: string }) => text.split(/\r?\n/).filter((l) => l.trim()).map((l, i) =>
  l.startsWith('#') ? <h3 key={i}>{l.replace(/^#+\s*/, '')}</h3>
    : l.startsWith('- ') ? <p key={i} className="point">{l.slice(2)}</p>
    : <p key={i}>{l}</p>)
