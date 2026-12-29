// What the scanner sends (see crates/moult-scan), and the sums the views show.

export type Safety = 'rebuild' | 'download' | 'data' | 'keep' | 'compact'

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
export type Outcome = { id: string; status: 'cleaned' | 'partly' | 'skipped'; freed: number; reason: string | null }
export type Drive = { name: string; total: number; free: number }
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

export function tree(drive: Drive, items: Item[]): Node {
  const area = (a: Item['area']) => items.filter((i) => i.area === a)
  const kids = [
    node('docker', 'Docker', area('docker'), groups(area('docker'))),
    node('build', 'Build folders', area('build'), groups(area('build'))),
    node('cache', 'Package caches', area('cache'), area('cache').map(leaf)),
  ].filter((n) => n.bytes > 0)
  const found = kids.reduce((n, k) => n + k.bytes, 0)
  const root = node('drive', drive.name, items, kids)
  const rest = Math.max(0, drive.total - drive.free - found)
  root.children.push({ id: 'rest', name: 'Everything else', bytes: rest, items: [], children: [], safety: 'keep' })
  return { ...root, bytes: found + rest }
}

export function find(root: Node, id: string): Node[] {
  if (root.id === id) return [root]
  for (const c of root.children) {
    const path = find(c, id)
    if (path.length) return [root, ...path]
  }
  return []
}
