import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import type { Start } from './App'
import { size, type Note } from './model'
import { Mark } from './parts/Mark'
import { span } from './pages/Tidy'

type Said = { title: string; text: string; short: string; amount: string; page: Start }
const many = (n: number, what: string) => `${n} ${what}${n === 1 ? '' : 's'}`

export function say(n: Note): Said {
  switch (n.kind) {
    case 'builds': return {
      title: `${size(n.bytes)} of leftovers`, short: 'Old build folders', amount: size(n.bytes), page: 'tidy',
      text: `${many(n.folders, 'build folder')} in projects you haven’t touched for ${span(n.months)}. They come back when you need them.`,
    }
    case 'low': return {
      title: `${n.drive} is nearly full`, short: `${n.drive} is nearly full`, amount: `${size(n.free)} left`, page: 'home',
      text: `Only ${size(n.free)} left. Moult can show you what’s safe to clear.`,
    }
    case 'fast': return {
      title: `${size(n.bytes)} gone from ${n.drive}`, short: `${n.drive} is filling fast`, amount: `${size(n.bytes)} gone`, page: 'home',
      text: `That’s within a day, and ${size(n.free)} is left. Moult can show you where it went.`,
    }
    case 'containers': return {
      title: many(n.count, 'old container'), short: 'Old containers', amount: String(n.count), page: 'docker',
      text: `Stopped for over ${n.days} days${n.bytes ? `, holding ${size(n.bytes)}` : ''}. Look before you remove: files saved inside one go with it.`,
    }
    case 'disk': return {
      title: `Docker can give back ${size(n.bytes)}`, short: 'Docker’s disk can shrink', amount: size(n.bytes), page: 'docker',
      text: 'It’s empty space inside Docker’s disk. Compacting returns it to Windows.',
    }
  }
}

/** The small window that says what Moult found in the background. */
export function Prompt() {
  const [found, setFound] = useState<Note[] | null>(null)
  const [error, setError] = useState('')
  const fail = (e: unknown) => setError(String(e))
  useEffect(() => void invoke<Note[]>('prompt_notes').then(setFound, fail), [])
  const answer = (page: Start | null) => void invoke('prompt_answer', { page }).catch(fail)
  const builds = found?.length === 1 && found[0].kind === 'builds' ? found[0] : undefined
  const off = (months: number) => void invoke('set_tidy', { on: false, months }).then(() => answer(null), fail)
  const list = found?.map(say) ?? []
  const one = list.length === 1 ? list[0] : undefined
  return (
    <main className="prompt">
      <div className="ask">
        <Mark />
        <div>
          <h1>{!found ? 'Moult' : one ? one.title : list.length ? `${list.length} things to look at` : 'All clear'}</h1>
          {one && <p>{one.text}</p>}
          {found && !list.length && <p>Nothing you asked Moult to watch needs you right now.</p>}
          {error && <p role="alert">{error}</p>}
        </div>
      </div>
      {list.length > 1 && <ul>{list.map((s) => <li key={s.short}><button onClick={() => answer(s.page)}><span>{s.short}</span><b>{s.amount}</b></button></li>)}</ul>}
      <div className="act">
        {builds
          ? <button className="plain first" onClick={() => off(builds.months)}>Stop asking</button>
          : <button className="plain first" onClick={() => answer('watch')}>Settings</button>}
        <button onClick={() => answer(null)}>{found && !list.length ? 'OK' : 'Not now'}</button>
        {one && <button className="go" onClick={() => answer(one.page)}>Show me</button>}
      </div>
    </main>
  )
}
