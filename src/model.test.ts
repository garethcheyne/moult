import { expect, test } from 'vitest'
import { address, ago, byHand, byKind, canAdd, careful, easy, gains, nameOf, onDrive, owners, parentOf, places, sameDisk, shown, size, unused, type Item } from './model'

const GB = 2 ** 30
const item = (o: Partial<Item>): Item => ({
  id: Math.random().toString(), area: 'build', group: '.next', name: 'x', path: 'C:\\x', bytes: GB, safety: 'rebuild', clean: 'folder',
  note: '', command: null, lastActive: null, shared: false, elsewhere: 0, unreadable: 0, ...o,
})

test('files shared with the pnpm store are not counted twice or added in bulk', () => {
  const shared = item({ shared: true, safety: 'download' })
  expect(gains([shared, item({})])).toEqual({ drive: GB, docker: 0 })
  expect(easy(shared)).toBe(false)
})

test('docker space is kept apart from drive space', () => {
  expect(gains([item({ area: 'docker', path: null }), item({})])).toEqual({ drive: GB, docker: GB })
})

test('only items Moult can clean are added, and data never in bulk', () => {
  expect(easy(item({ safety: 'data' }))).toBe(false)
  expect([canAdd(item({})), canAdd(item({ clean: 'no' }))]).toEqual([true, false])
})

test('docker items are kept apart from every drive', () => {
  const list = [item({}), item({ area: 'docker', path: null })]
  expect(onDrive(list, 'C:').map((i) => i.area)).toEqual(['build'])
  expect(onDrive(list, 'D:')).toHaveLength(0)
})

test('each label is added up once, largest first', () => {
  const list = [item({ safety: 'keep' }), item({ safety: 'data', bytes: 5 * GB }), item({ safety: 'keep' }), item({ safety: 'download', shared: true })]
  expect(byKind(list)).toEqual([{ kind: 'data', bytes: 5 * GB }, { kind: 'keep', bytes: 2 * GB }])
})

test('folders know what can go inside them', () => {
  const p = places([
    item({ path: 'C:\\a\\web\\.next' }),
    item({ path: 'C:\\a\\web\\dist', safety: 'data', clean: 'no' }),
    item({ path: 'C:\\ab\\.next' }),
    item({ path: 'C:\\temp', name: 'old' }), item({ path: 'C:\\temp', name: 'recent', safety: 'keep', clean: 'no' }),
  ])
  expect(p.within('C:\\a')).toBe(GB)
  expect(p.within('C:\\')).toBe(3 * GB)
  expect(p.kind('C:\\A\\web\\.next\\cache')).toBe('rebuild')
  expect(p.kind('C:\\a\\web')).toBe('other')
  expect(p.at('C:\\temp')).toBeUndefined()
})

test('a file inside an app’s folder belongs to that app', () => {
  const o = owners([{ path: 'C:\\Users\\me\\.lmstudio', app: 'LM Studio', id: 'x', program: false, missing: false }])
  expect(o.of('c:\\users\\me\\.lmstudio\\models\\a.gguf')?.app).toBe('LM Studio')
  expect(o.of('C:\\Users\\me\\.lmstudio2')).toBeUndefined()
  expect(o.at('C:\\Users\\me')).toBeUndefined()
})

test('text', () => {
  expect([size(159 * GB), size(1.5 * GB), size(5 * 2 ** 20), size(3), size(0)]).toEqual(['159 GB', '1.5 GB', '5 MB', 'under 1 MB', '0 GB'])
  const now = 1e12
  expect([0, 1, 20, 100, 800].map((d) => ago(now - d * 86_400_000, now))).toEqual(['today', '1 day ago', '2 weeks ago', '3 months ago', '2 years ago'])
})

test('files that may hold something precious are never part of select all', () => {
  expect(careful('C:\\Mail\\me.ost', undefined)).toBe('Holds a mailbox')
  expect(careful('D:\\vm\\ext4.VHDX', undefined)).toMatch(/virtual/)
  expect(careful('C:\\Users\\g\\AppData\\Roaming\\Thing\\blob.bin', undefined)).toBeTruthy()
  expect(careful('C:\\Games\\x.pak', 'Steam')).toBe('Steam uses it')
  expect(careful('C:\\Users\\g\\Downloads\\setup.iso', undefined)).toBeUndefined()
  expect(careful('C:\\Users\\g\\AppData\\Local\\Temp\\old.zip', undefined)).toBeUndefined()
})

test('volumes are removed one at a time, never ticked', () => {
  const volume = item({ area: 'docker', safety: 'data', clean: 'no', command: 'docker volume rm db' })
  expect([byHand(volume), canAdd(volume), easy(volume)]).toEqual([true, false, false])
  expect(byHand(item({ area: 'build', safety: 'data', clean: 'no' }))).toBe(false)
})

test('paths on a server and on this PC are both understood', () => {
  expect([parentOf('/var/log'), parentOf('/var'), parentOf('/')]).toEqual(['/var', '/', null])
  expect([parentOf('C:\\a\\b'), parentOf('C:\\a'), parentOf('C:\\')]).toEqual(['C:\\a', 'C:\\', null])
  expect([nameOf('/var/log'), nameOf('/'), nameOf('C:\\a\\b'), nameOf('C:\\')]).toEqual(['log', '/', 'b', 'C:'])
  const where = places([item({ path: '/home/ann/.npm', safety: 'download', clean: 'no' })])
  expect([where.kind('/home/ann/.npm/x/y'), where.kind('/home/ANN/.npm'), where.kind('/home')]).toEqual(['download', 'other', 'other'])
})

test('a whole address can be typed in one box', () => {
  expect(address('nas.local')).toEqual({ host: 'nas.local' })
  expect(address(' me@10.0.0.5:2222 ')).toEqual({ host: '10.0.0.5', user: 'me', port: 2222 })
  expect(address('ssh://me@[fe80::1]:22/')).toEqual({ host: '[fe80::1]', user: 'me', port: 22 })
  expect(address('two words')).toEqual({ host: 'two words' })
})

test('versions show as a date and a count', () => {
  expect([shown('2026.12.30+1'), shown('2027.1.5+12'), shown('0.1.0')]).toEqual(['2026.12.30.1', '2027.01.05.12', '0.1.0'])
})

test('mapped letters that lead to one disk count once', () => {
  const d = (name: string, total: number, free: number) => ({ name, label: '', kind: 'network' as const, total, free })
  const sets = sameDisk([d('V:', 10_000, 4000), d('W:', 10_000, 4001), d('X:', 10_000, 900), d('Y:', 0, 0), d('Z:', 0, 0)])
  expect(sets.map((l) => l.map((x) => x.name))).toEqual([['V:', 'W:'], ['X:'], ['Y:'], ['Z:']])
})

test('only build folders that come back count as old', () => {
  const now = 1000 * 86_400_000
  const aged = (days: number, over: Partial<Item> = {}) => item({ area: 'build', safety: 'download', clean: 'folder', lastActive: now - days * 86_400_000, ...over })
  expect([unused(aged(95), 3, now), unused(aged(85), 3, now), unused(aged(85), 2, now)]).toEqual([true, false, true])
  expect([aged(900, { safety: 'data', clean: 'no' }), aged(900, { shared: true }), aged(900, { area: 'cache' }), aged(0, { lastActive: null })].some((i) => unused(i, 1, now))).toBe(false)
})
