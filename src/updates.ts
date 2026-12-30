import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useState } from 'react'

export type News = { version: string; notes: string }

/** Looks for a newer Moult when it starts, unless that's turned off. */
export function useUpdates() {
  const [version, setVersion] = useState('')
  /** Runs from its own folder, so the user replaces it by hand. */
  const [portable, setPortable] = useState(false)
  const [auto, setAuto] = useState(true)
  const [news, setNews] = useState<News | null>(null)
  const [state, setState] = useState<'idle' | 'busy' | 'done'>('idle')
  const [error, setError] = useState('')
  const check = useCallback(async () => {
    setError('')
    setState('busy')
    try {
      setNews(await invoke<News | null>('check_update'))
      setState('done')
    } catch (e) {
      setError(String(e))
      setState('idle')
    }
  }, [])
  useEffect(() => {
    getVersion().then(setVersion, () => {})
    invoke<boolean>('portable').then(setPortable, () => {})
    invoke<boolean>('auto_update').then((on) => {
      setAuto(on)
      if (on) void check()
    }, () => {})
  }, [check])
  const choose = (on: boolean) => invoke('set_auto_update', { on }).then(() => setAuto(on), (e) => setError(String(e)))
  return { version, portable, auto, choose, news, checking: state === 'busy', checked: state === 'done', error, check }
}
export type Updates = ReturnType<typeof useUpdates>
