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
  /** Bytes of files that also have a name somewhere else, so they stay. Not in `bytes`. */
  elsewhere: number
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
/** What the user changed about which folders count as build output or caches. */
export type Rules = {
  off: string[]
  names: { dir: string; beside: string | null; safety: Safety }[]
  folders: { path: string; safety: Safety }[]
}
export type Builtin = { id: string; cache: boolean; tool: string; name: string; place: string; safety: Safety }
export type AllRules = Rules & { builtin: Builtin[] }
export type Outcome = { id: string; status: 'cleaned' | 'partly' | 'skipped'; freed: number; reason: string | null }
/** `total` is 0 for a network drive that doesn’t answer. */
export type Drive = { name: string; label: string; kind: 'fixed' | 'removable' | 'network'; total: number; free: number }
/** Mapped letters often lead to one disk. Those report the same size and, bar a moment’s change, the same free space. */
export function sameDisk(drives: Drive[]): Drive[][] {
  const out: Drive[][] = []
  for (const d of drives) {
    const twin = out.find(([o]) => d.total > 0 && o.total === d.total && Math.abs(o.free - d.free) <= d.total / 1000)
    twin ? twin.push(d) : out.push([d])
  }
  return out
}
export type Repo = {
  path: string
  name: string
  state: 'synced' | 'extras' | 'moved' | 'onlyHere' | 'noRemote' | 'unreachable' | 'linked' | 'notGit'
  reasons: string[]
  /** Everything that is only here because Git ignores it. */
  local: string[]
  branch: string | null
  web: string | null
  host: string | null
  lastCommit: number | null
  /** Branches with commits the remote doesn’t have. */
  push: { branch: string; remote: string; to: string; commits: number; new: boolean }[]
  /** Set if this is only the files directly in a folder: their size. */
  loose: number | null
}
/** A server Moult has its own key for. */
export type Device = { id: string; name: string; host: string; port: number; user: string; /** Whether the user lets Moult delete there. */ cleaning: boolean }
export type Disk = { path: string; total: number; used: number; free: number }
/** What a server says about itself. */
export type Look = { name: string; system: string; disks: Disk[]; network: string[]; admin: boolean; docker: Item[]; /** Why Moult never deletes there, if it doesn’t. */ viewOnly: string | null }
export type HostKey = { key: string; fingerprint: string; kind: string; known: boolean | null }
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
  /** Docker runs, but didn’t say what it holds. */
  unknown: boolean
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
  if (gb >= 1000) return `${(gb / 1024).toFixed(1)} TB`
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

/** What removing it gives back. Mostly shared files stay, and those of pnpm count under its store. */
export const counted = (i: Item) => (i.shared ? 0 : i.bytes)
/** Can go in bulk. Anything else needs a decision about that one item. */
export const easy = (i: Item) => (i.safety === 'rebuild' || i.safety === 'download') && !i.shared
export const canAdd = (i: Item) => i.clean !== 'no'
/** Docker things that need a decision each, such as volumes. */
export const byHand = (i: Item) => i.area === 'docker' && i.safety === 'data' && !!i.command
export const total = (items: Item[]) => items.reduce((n, i) => n + counted(i), 0)

/** Bytes under each label, largest first. */
export function byKind(items: Item[]): { kind: Safety; bytes: number }[] {
  return [...Map.groupBy(items, (i) => i.safety)]
    .map(([kind, list]) => ({ kind, bytes: total(list) }))
    .filter((p) => p.bytes > 0)
    .sort((a, b) => b.bytes - a.bytes)
}

/** Space freed on the drive, and space freed only inside Docker's virtual disk. */
export function gains(items: Item[]) {
  return {
    drive: total(items.filter((i) => i.area !== 'docker')),
    docker: total(items.filter((i) => i.area === 'docker')),
  }
}

const letter = (path: string | null | undefined) => path?.replace(/^\\\\\?\\/, '').slice(0, 2).toUpperCase()

/** Docker's items have no place of their own on a drive. */
export const onDrive = (items: Item[], drive: string) => items.filter((i) => i.area !== 'docker' && letter(i.path) === drive.toUpperCase())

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

/** Paths on a server start with `/`; those on this PC with a drive. */
const slash = (path: string) => (path.startsWith('/') ? '/' : '\\')
/** Case matters on a server. */
const fold = (path: string) => (path.startsWith('/') ? path : path.toLowerCase())
export const same = (a: string, b: string) => fold(a) === fold(b)
export function parentOf(path: string): string | null {
  const s = slash(path)
  const p = path.endsWith(s) ? path.slice(0, -1) : path
  const cut = p.lastIndexOf(s)
  if (s === '/') return cut < 0 ? null : p.slice(0, cut) || '/'
  return cut < 0 ? null : cut === 2 ? p.slice(0, 3) : p.slice(0, cut)
}
export const nameOf = (path: string) => path.replace(/[\\/]$/, '').split(slash(path)).pop() || path
/** Whether a path is a folder or something in it. */
const holds = (base: string, path: string) => path === base || path.startsWith(base.endsWith(slash(base)) ? base : base + slash(base))

/** Reads “me@server:2222” typed into one box. */
export function address(text: string): { host: string; user?: string; port?: number } {
  const [, user, bare, port] = /^(?:ssh:\/\/)?(?:([^@\s]+)@)?(\[[^\]]+\]|[^:\s]+)(?::(\d+))?\/?$/.exec(text.trim()) ?? []
  return bare ? { host: bare, user, port: port ? Number(port) : undefined } : { host: text.trim() }
}

/** What some well-known files and folders are for. */
export const ABOUT: Record<string, string> = {
  'pagefile.sys': 'Windows uses it as extra memory',
  'swapfile.sys': 'Windows uses it as extra memory',
  'hiberfil.sys': 'Holds memory while the PC hibernates',
  winsxs: 'Windows component store',
  '$recycle.bin': 'Recycle Bin',
}

export type Places = ReturnType<typeof places>

/** Looks up what a scan found by folder. */
export function places(items: Item[]) {
  const byPath = new Map<string, Item[]>()
  for (const i of items) {
    const key = i.path && fold(i.path)
    if (key) byPath.set(key, [...(byPath.get(key) ?? []), i])
  }
  const list = [...byPath]
  /** The one item at a path. Temp holds two, so it has none. */
  const at = (path: string) => {
    const found = byPath.get(fold(path))
    return found?.length === 1 ? found[0] : undefined
  }
  return {
    at,
    /** The label of a path, or of the found folder it is inside. */
    kind(path: string): Kind {
      const s = slash(path)
      for (let p = path; p.length > 1; p = p.slice(0, Math.max(0, p.lastIndexOf(s)))) {
        const i = at(p)
        if (i) return i.safety
      }
      return 'other'
    },
    /** What inside a folder can be cleaned in bulk. */
    inside(path: string) {
      const base = fold(path)
      return list.flatMap(([p, found]) => (holds(base, p) ? found.filter((i) => easy(i) && canAdd(i)) : []))
    },
    /** Bytes inside a folder that can be cleaned in bulk. */
    within(path: string) {
      const base = fold(path)
      return list.reduce((n, [p, found]) => (holds(base, p) ? n + total(found.filter((i) => easy(i) && canAdd(i))) : n), 0)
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

/** A version as people see it: 2026.12.30+1 is 2026.12.30.1. */
export const shown = (version: string) => {
  const [date, build] = version.split('+')
  return build ? `${date.split('.').map((n) => n.padStart(2, '0')).join('.')}.${build}` : version
}

/** Less than this isn’t worth asking about after signing in. */
export const WORTH = 2 ** 30
/** A build folder in a project nobody has touched for a while. The same choice as `unused` in tidy.rs. */
export const unused = (i: Item, months: number, now = Date.now()) =>
  i.area === 'build' && easy(i) && canAdd(i) && i.lastActive !== null && now - i.lastActive > months * 2_627_000_000

/** Something to watch, and when it’s worth saying: gigabytes, or days for containers. */
export type Limit = { on: boolean; at: number }
/** What Moult looks at from its icon by the clock. */
export type Watch = { on: boolean; low: Limit; fast: Limit; containers: Limit; disk: Limit }
/** Something the watcher found. */
export type Note =
  | { kind: 'builds'; folders: number; bytes: number; months: number }
  | { kind: 'low'; drive: string; free: number }
  | { kind: 'fast'; drive: string; bytes: number; free: number }
  | { kind: 'containers'; count: number; bytes: number; days: number }
  | { kind: 'disk'; bytes: number }

/** Someone who has signed in to this PC. */
export type User = {
  sid: string; name: string; folder: string; account: 'local' | 'work' | 'missing'; admin: boolean
  lastUsed: number | null
  /** Why nothing of theirs can be removed. */
  locked: string | null
  /** Why their account must stay, even if their files go. */
  keepAccount: string | null
}
export type UserSize = { bytes: number; personal: [string, number][]; unreadable: number }
