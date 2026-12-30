import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { size } from './model'
import { Mark } from './parts/Mark'
import { span } from './pages/Tidy'

type Old = { folders: number; bytes: number; months: number }

/** The small window that asks about old projects after signing in to Windows. */
export function Prompt() {
  const [old, setOld] = useState<Old | null>(null)
  const [error, setError] = useState('')
  const fail = (e: unknown) => setError(String(e))
  useEffect(() => void invoke<Old>('tidy_found').then(setOld, fail), [])
  const answer = (show: boolean) => void invoke('tidy_answer', { show }).catch(fail)
  const off = () => void invoke('set_tidy', { on: false, months: old?.months ?? 3 }).then(() => answer(false), fail)
  return (
    <main className="prompt">
      <div className="ask">
        <Mark />
        <div>
          <h1>{old ? `${size(old.bytes)} of leftovers` : 'Moult'}</h1>
          {old && <p>{old.folders} build folder{old.folders > 1 ? 's' : ''} in projects you haven’t touched for {span(old.months)}. They come back when you need them.</p>}
          {error && <p role="alert">{error}</p>}
        </div>
      </div>
      <div className="act">
        <button className="plain first" onClick={off}>Stop asking</button>
        <button onClick={() => answer(false)}>Not now</button>
        <button className="go" onClick={() => answer(true)}>Show me</button>
      </div>
    </main>
  )
}
