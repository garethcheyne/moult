import { Channel } from '@tauri-apps/api/core'
import { invoke } from './issues'
import { useCallback, useEffect, useRef, useState } from 'react'
import type { Docker, Drive, Item, Message, Owned } from './model'

export type Info = { drives: Drive[]; roots: string[] }
export type Found = { items: Item[]; docker: Docker | null; files: number; badRoots: string[] }
const EMPTY: Found = { items: [], docker: null, files: 0, badRoots: [] }

/** Looks for caches and Docker storage, and reads every folder on the chosen drive. */
export function useScan(driveName: string) {
  const [info, setInfo] = useState<Info>({ drives: [], roots: [] })
  const [found, setFound] = useState(EMPTY)
  const [owned, setOwned] = useState<Owned[]>([])
  const [scanning, setScanning] = useState(false)
  const [stopped, setStopped] = useState(false)
  const [error, setError] = useState('')
  /** When each drive's folders were last read, or 0 before anything can be shown. */
  const [trees, setTrees] = useState<Record<string, number>>({})
  const [walking, setWalking] = useState<{ files: number; bytes: number } | null>(null)
  const run = useRef(0)
  const walk = useRef(0)
  /** The drive being read. */
  const reading = useRef<string | null>(null)

  const scan = useCallback(async () => {
    const mine = ++run.current
    const live = () => mine === run.current
    let next: Found = EMPTY
    let items: Item[] = []
    let timer = 0
    // Items arrive in bursts, so redraw a few times a second at most.
    const flush = () => {
      timer = 0
      if (live()) setFound({ ...next, items: [...items] })
    }
    const channel = new Channel<Message>()
    channel.onmessage = (m) => {
      if (m.type === 'item') items.push(m.data)
      else if (m.type === 'docker') next = { ...next, docker: m.data }
      else if (m.type === 'files') next = { ...next, files: m.data }
      else next = { ...next, badRoots: [...next.badRoots, m.data] }
      timer ||= window.setTimeout(flush, 200)
    }
    setError('')
    setStopped(false)
    setFound(EMPTY)
    setScanning(true)
    try {
      setInfo(await invoke<Info>('info'))
      // Labels only, so the scan doesn’t wait for them or fail with them.
      invoke<Owned[]>('app_folders').then((o) => live() && setOwned(o), () => {})
      const finished = await invoke<boolean>('scan', { channel })
      if (live()) setStopped(!finished)
    } catch (e) {
      if (live()) setError(String(e))
    }
    if (live()) setScanning(false)
  }, [])
  useEffect(() => void scan(), [scan])

  // Reads every folder on the chosen drive, once per scan.
  const drive = info.drives.find((d) => d.name === driveName) ?? info.drives[0]
  const name = drive?.name
  const online = !!drive?.total
  useEffect(() => {
    if (!name || !online || name in trees) return
    const mine = ++walk.current
    const live = () => mine === walk.current
    const channel = new Channel<{ files: number; bytes: number }>()
    channel.onmessage = (w) => {
      if (!live()) return
      setWalking((old) => old && w)
      // A new number makes the folder views read the latest sizes.
      setTrees((t) => ({ ...t, [name]: Date.now() }))
    }
    // Starting this one cancels the other, which must be read again when it's next opened.
    const cut = reading.current
    reading.current = name
    setTrees((t) => {
      const next = { ...t, [name]: 0 }
      if (cut && cut !== name) delete next[cut]
      return next
    })
    setWalking({ files: 0, bytes: 0 })
    const end = (at: number) => {
      reading.current = null
      setTrees((t) => ({ ...t, [name]: at }))
      setWalking(null)
    }
    invoke<boolean>('scan_drive', { drive: name, channel }).then((ok) => {
      if (!live()) return
      end(Date.now())
      if (!ok) setStopped(true)
    }, (e) => {
      if (!live()) return
      end(0)
      setError(String(e))
    })
  }, [name, online, trees])

  const rescan = () => {
    reading.current = null
    setTrees({})
    void scan()
  }
  /** Takes deleted paths out of view without reading the whole drive again. */
  const forget = async (inside: (path: string | null) => boolean) => {
    setFound((f) => ({ ...f, items: f.items.filter((i) => !inside(i.path)) }))
    setInfo(await invoke<Info>('info'))
    if (name) setTrees((t) => ({ ...t, [name]: Date.now() }))
  }
  /** Docker keeps the space until a compact, so it moves to the trapped part. */
  const dockerRemoved = (gone: Item) => setFound((f) => ({
    ...f,
    docker: f.docker && { ...f.docker, usedBytes: f.docker.usedBytes && Math.max(0, f.docker.usedBytes - gone.bytes) },
    items: f.items.filter((i) => i.id !== gone.id).map((i) => (i.safety === 'compact' ? { ...i, bytes: i.bytes + gone.bytes } : i)),
  }))
  return {
    info, found, owned, drive, scanning, walking, stopped, error, setError, rescan, forget,
    setRoots: (roots: string[]) => setInfo((i) => ({ ...i, roots })), dockerRemoved,
    version: (name && trees[name]) || 0, busy: scanning || !!walking,
  }
}
