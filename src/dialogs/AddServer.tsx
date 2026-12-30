import { invoke } from '@tauri-apps/api/core'
import { useState, type FormEvent } from 'react'
import { address, type Device, type HostKey } from '../model'
import { Dialog } from '../parts/ui'

/** Adds a server: its address, then its key to confirm, then one sign-in. */
export function AddServer({ onClose }: { onClose: (added?: Device) => void }) {
  const [form, setForm] = useState({ host: '', port: '22', user: '', name: '' })
  const [shown, setShown] = useState<HostKey | null>(null)
  const [way, setWay] = useState<'password' | 'keyFile'>('password')
  const [secret, setSecret] = useState('')
  const [path, setPath] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const set = (k: keyof typeof form) => (e: { target: { value: string } }) => setForm({ ...form, [k]: e.target.value })
  const server = { host: form.host.trim(), port: Number(form.port) || 0, user: form.user.trim() }

  const run = async (work: () => Promise<void>) => {
    setBusy(true)
    setError('')
    try {
      await work()
    } catch (e) {
      setError(String(e))
    }
    setBusy(false)
  }
  /** Moves the parts of “me@server:2222” into their own boxes. */
  const split = () => {
    const { host, user, port } = address(form.host)
    const next = { ...form, host, user: user ?? form.user, port: port ? String(port) : form.port }
    setForm(next)
    return { host, user: next.user.trim(), port: Number(next.port) || 0 }
  }
  const find = (e: FormEvent) => {
    e.preventDefault()
    const at = split()
    void run(async () => setShown(await invoke<HostKey>('host_key', { server: at })))
  }
  const signIn = (e: FormEvent) => {
    e.preventDefault()
    void run(async () => {
      const login = way === 'password' ? { kind: way, password: secret } : { kind: way, path, passphrase: secret }
      const added = await invoke<Device>('add_device', { name: form.name, server, hostKey: shown!.key, login })
      setSecret('')
      onClose(added)
    })
  }

  if (!shown) {
    return (
      <Dialog title="Add a server" locked={busy} onClose={() => onClose()}>
        <form className="form" onSubmit={find}>
          <p>Moult connects over SSH and only looks. It works with Linux, macOS and most storage boxes.</p>
          <div className="fields">
            <label>Address<input autoFocus required placeholder="Name or IP address" spellCheck={false} value={form.host} onChange={set('host')} onBlur={split} /></label>
            <label className="short">Port<input required inputMode="numeric" value={form.port} onChange={set('port')} /></label>
          </div>
          <label>User name<input spellCheck={false} autoCapitalize="off" value={form.user} onChange={set('user')} />
            <small className="dim">Moult sees what this account can see. An administrator sees the whole disk.</small></label>
          <label>Name in Moult, if you want one<input placeholder="The server’s own name" value={form.name} onChange={set('name')} /></label>
          {error && <p className="note warn" role="alert">{error}</p>}
          <div className="act">
            <button type="button" className="plain" disabled={busy} onClick={() => onClose()}>Cancel</button>
            <button className="go" disabled={busy}>{busy ? 'Connecting…' : 'Continue'}</button>
          </div>
        </form>
      </Dialog>
    )
  }
  return (
    <Dialog title={`Sign in to ${server.host}`} locked={busy} onClose={() => onClose()}>
      <form className="form" onSubmit={signIn}>
        <div className={shown.known === false ? 'note warn' : 'note'}>
          {shown.known === true && <p>This is the same server this PC already trusts.</p>}
          {shown.known === null && <p>First time here. If you can, check that the server shows the same fingerprint:</p>}
          {shown.known === false && <p><b>This isn’t the key this PC has trusted for this server before.</b> Go on only if you know why, such as a reinstall.</p>}
          <code>{shown.kind} {shown.fingerprint}</code>
        </div>
        <div className="tabs" role="group" aria-label="How to sign in">
          <button type="button" aria-pressed={way === 'password'} onClick={() => { setWay('password'); setSecret('') }}>Password</button>
          <button type="button" aria-pressed={way === 'keyFile'} onClick={() => { setWay('keyFile'); setSecret('') }}>Key file</button>
        </div>
        {way === 'keyFile' && (
          <div className="row two">
            <code>{path || 'No key chosen'}</code>
            <button type="button" onClick={async () => { const p = await invoke<string | null>('pick_key'); if (p) setPath(p) }}>Choose…</button>
          </div>
        )}
        <label>{way === 'password' ? `Password for ${server.user}` : 'Passphrase, if the key has one'}
          <input key={way} type="password" autoFocus autoComplete="off" required={way === 'password'} value={secret} onChange={(e) => setSecret(e.target.value)} /></label>
        <p className="dim">You only do this once. Moult then adds a key of its own to {server.user}’s authorized_keys and uses that. The key is encrypted for your Windows account, and what you type here isn’t saved.</p>
        {error && <p className="note warn" role="alert">{error}</p>}
        <div className="act">
          <button type="button" className="plain" disabled={busy} onClick={() => { setShown(null); setSecret(''); setError('') }}>Back</button>
          <button className="go" disabled={busy || (way === 'keyFile' && !path)}>{busy ? 'Signing in…' : 'Sign in and add key'}</button>
        </div>
      </form>
    </Dialog>
  )
}
