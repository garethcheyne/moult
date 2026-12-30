// What the scanner sends (see crates/moult-scan), and the sums the views show.

export type Safety = 'rebuild' | 'download' | 'data' | 'keep' | 'compact'

/** `other`: ordinary files, which Moult has no opinion about. */
export type Kind = Safety | 'other'

export type Item = {
  id: string
  area: 'build' | 'cache' | 'docker'
  group: string
  name: string
  path: string | null
  bytes: number
  safety: Safety
  /** How Moult may remove it. `no`: it can’t. */
  clean: 'no' | 'folder' | 'command' | 'commandOnly' | 'oldTemp'
  note: string
  command: string | null
  lastActive: number | null
  shared: boolean
  unreadable: number
}
export type Entry = {
  name: string
  path: string
  folder: boolean
  bytes: number
  files: number
  modified: number
  unreadable: number
  children: Entry[]
}
/** A folder that belongs to an app. */
export type Owned = {
  path: string
  app: string
  /** Set if Windows lists the app as installed. */
  id: string | null
  program: boolean
  /** A desktop app that Windows doesn’t list, so this may be left over. */
  missing: boolean
}
export type Outcome = { id: string; status: 'cleaned' | 'partly' | 'skipped'; freed: number; reason: string | null }
export type Drive = { name: string; total: number; free: number }
export type Repo = {
  path: string
  name: string
  state: 'synced' | 'extras' | 'moved' | 'onlyHere' | 'noRemote' | 'unreachable' | 'linked' | 'notGit'
  reasons: string[]
  branch: string | null
  web: string | null
  host: string | null
  lastCommit: number | null
  /** Branches with commits the remote doesn’t have. */
  push: { branch: string; remote: string; to: string; commits: number; new: boolean }[]
  /** Set if this is only the files directly in a folder: their size. */
  loose: number | null
}
/** Files Windows keeps memory in. */
export type Memory = {
  pageBytes: number
  pageUsed: number
  pagePeak: number
  sizing: 'automatic' | 'slim' | 'custom'
  hibernateBytes: number
  battery: boolean
}
export type Docker = {
  state: 'notInstalled' | 'notRunning' | 'ready'
  diskPath: string | null
  diskBytes: number | null
  usedBytes: number | null
}
export type Message =
  | { type: 'item'; data: Item }
  | { type: 'docker'; data: Docker }
  | { type: 'badRoot'; data: string }
  | { type: 'files'; data: number }

export type Node = { id: string; name: string; bytes: number; items: Item[]; children: Node[]; safety: Safety }

export const LABEL: Record<Safety, string> = {
  rebuild: 'Rebuilds itself',
  download: 'Needs a download',
  data: 'Check first',
  keep: 'Leave alone',
  compact: 'Needs a compact',
}

/** Sizes use 1024s and say GB, as Explorer does. */
export function size(bytes: number): string {
  const gb = bytes / 2 ** 30
  if (gb >= 100) return `${Math.round(gb)} GB`
  if (gb >= 0.95) return `${gb.toFixed(1)} GB`
  const mb = bytes / 2 ** 20
  return mb >= 1 ? `${Math.round(mb)} MB` : bytes > 0 ? 'under 1 MB' : '0 GB'
}

export function ago(ms: number, now = Date.now()): string {
  const days = Math.floor((now - ms) / 86_400_000)
  if (days < 1) return 'today'
  const [n, unit] = days < 14 ? [days, 'day'] : days < 60 ? [Math.floor(days / 7), 'week'] : days < 730 ? [Math.floor(days / 30.4), 'month'] : [Math.floor(days / 365), 'year']
  return `${n} ${unit}${n === 1 ? '' : 's'} ago`
}

/** Files shared with the pnpm store already count there. */
export const counted = (i: Item) => (i.shared ? 0 : i.bytes)
/** Can go in bulk. Anything else needs a decision about that one item. */
export const easy = (i: Item) => (i.safety === 'rebuild' || i.safety === 'download') && !i.shared
export const canAdd = (i: Item) => i.clean !== 'no'
/** Docker things that need a decision each, such as volumes. */
export const byHand = (i: Item) => i.area === 'docker' && i.safety === 'data' && !!i.command
export const total = (items: Item[]) => items.reduce((n, i) => n + counted(i), 0)

/** Space freed on the drive, and space freed only inside Docker's virtual disk. */
export function gains(items: Item[]) {
  return {
    drive: total(items.filter((i) => i.area !== 'docker')),
    docker: total(items.filter((i) => i.area === 'docker')),
  }
}

const letter = (path: string | null | undefined) => path?.replace(/^\\\\\?\\/, '').slice(0, 2).toUpperCase()

/** Docker items sit wherever its virtual disk is. */
export function onDrive(items: Item[], drive: string, docker: Docker | null): Item[] {
  return items.filter((i) => (i.area === 'docker' ? letter(docker?.diskPath) : letter(i.path)) === drive.toUpperCase())
}

function node(id: string, name: string, items: Item[], children: Node[]): Node {
  const by = new Map<Safety, number>()
  for (const i of items) by.set(i.safety, (by.get(i.safety) ?? 0) + counted(i))
  const safety = [...by].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 'keep'
  return { id, name, items, children: children.sort((a, b) => b.bytes - a.bytes), bytes: total(items), safety }
}
const leaf = (i: Item) => node(i.id, i.name, [i], [])

export function groups(items: Item[]): Node[] {
  return [...Map.groupBy(items, (i) => i.group)]
    .map(([name, list]) => node(`${list[0].area}/${name}`, name, list, list.map(leaf)))
    .sort((a, b) => b.bytes - a.bytes)
}

export type Places = ReturnType<typeof places>

/** Looks up what a scan found by folder. */
export function places(items: Item[]) {
  const byPath = new Map<string, Item[]>()
  for (const i of items) {
    const key = i.path?.toLowerCase()
    if (key) byPath.set(key, [...(byPath.get(key) ?? []), i])
  }
  const list = [...byPath]
  /** The one item at a path. Temp holds two, so it has none. */
  const at = (path: string) => {
    const found = byPath.get(path.toLowerCase())
    return found?.length === 1 ? found[0] : undefined
  }
  return {
    at,
    /** The label of a path, or of the found folder it is inside. */
    kind(path: string): Kind {
      for (let p = path; p.length > 2; p = p.slice(0, Math.max(0, p.lastIndexOf('\\')))) {
        const i = at(p)
        if (i) return i.safety
      }
      return 'other'
    },
    /** What inside a folder can be cleaned in bulk. */
    inside(path: string) {
      const base = path.toLowerCase().replace(/\\$/, '')
      return list.flatMap(([p, found]) => (p === base || p.startsWith(base + '\\') ? found.filter((i) => easy(i) && canAdd(i)) : []))
    },
    /** Bytes inside a folder that can be cleaned in bulk. */
    within(path: string) {
      const base = path.toLowerCase().replace(/\\$/, '')
      return list.reduce((n, [p, found]) => (p === base || p.startsWith(base + '\\') ? n + total(found.filter((i) => easy(i) && canAdd(i))) : n), 0)
    },
  }
}

/** Finds the app a path belongs to. */
export function owners(list: Owned[]) {
  const byPath = new Map(list.map((o) => [o.path.toLowerCase(), o]))
  const at = (path: string) => byPath.get(path.toLowerCase())
  return {
    at,
    /** The app of the path itself, or of the nearest folder around it. */
    of(path: string) {
      for (let p = path; p.length > 2; p = p.slice(0, Math.max(0, p.lastIndexOf('\\')))) {
        const o = at(p)
        if (o) return o
      }
      return undefined
    },
  }
}

const HOLDS: [RegExp, string][] = [
  [/\.(ost|pst)$/i, 'Holds a mailbox'],
  [/\.(vhdx?|avhdx|vmdk|vdi|qcow2|vmem)$/i, 'Holds a virtual computer’s disk'],
  [/\.(mdf|ldf|ndf|sqlite3?|db|mdb|accdb|bak)$/i, 'May hold a database'],
  [/\.(kdbx|pfx|p12|pem|key)$/i, 'Holds passwords or keys'],
]
/** Why a file needs a look before it goes, or nothing. “Select all” skips these. */
export function careful(path: string, app: string | undefined): string | undefined {
  const hit = HOLDS.find(([end]) => end.test(path))
  if (hit) return hit[1]
  if (app) return `${app} uses it`
  return /\\AppData\\(?!Local\\Temp\\)/i.test(path) ? 'An app keeps it here' : undefined
}
