import { expect, test } from 'vitest'
import { ago, canAdd, easy, gains, onDrive, size, tree, type Docker, type Item } from './model'

const GB = 2 ** 30
const item = (o: Partial<Item>): Item => ({
  id: Math.random().toString(), area: 'build', group: '.next', name: 'x', path: 'C:\\x', bytes: GB, safety: 'rebuild',
  note: '', command: null, lastActive: null, shared: false, unreadable: 0, ...o,
})
const docker: Docker = { state: 'ready', diskPath: 'D:\\docker.vhdx', diskBytes: 9, usedBytes: 1 }

test('files shared with the pnpm store are not counted twice or added in bulk', () => {
  const shared = item({ shared: true, safety: 'download' })
  expect(gains([shared, item({})])).toEqual({ drive: GB, docker: 0 })
  expect(easy(shared)).toBe(false)
})

test('docker space is kept apart from drive space', () => {
  expect(gains([item({ area: 'docker', path: null }), item({})])).toEqual({ drive: GB, docker: GB })
})

test('data is never bulk-added; compact and keep cannot be added', () => {
  expect(easy(item({ safety: 'data' }))).toBe(false)
  expect(['data', 'keep', 'compact'].map((s) => canAdd(item({ safety: s as Item['safety'] })))).toEqual([true, false, false])
})

test('docker items belong to the drive with its virtual disk', () => {
  const list = [item({}), item({ area: 'docker', path: null })]
  expect(onDrive(list, 'C:', docker).map((i) => i.area)).toEqual(['build'])
  expect(onDrive(list, 'D:', docker).map((i) => i.area)).toEqual(['docker'])
  expect(onDrive(list, 'C:', null)).toHaveLength(1)
})

test('the map adds up to the space in use', () => {
  const t = tree({ name: 'C:', total: 10 * GB, free: 4 * GB }, [item({}), item({ area: 'cache', group: 'Package caches' })])
  expect(t.bytes).toBe(6 * GB)
  expect(t.children.reduce((n, c) => n + c.bytes, 0)).toBe(6 * GB)
})

test('text', () => {
  expect([size(159 * GB), size(1.5 * GB), size(5 * 2 ** 20), size(3), size(0)]).toEqual(['159 GB', '1.5 GB', '5 MB', 'under 1 MB', '0 GB'])
  const now = 1e12
  expect([0, 1, 20, 100, 800].map((d) => ago(now - d * 86_400_000, now))).toEqual(['today', '1 day ago', '2 weeks ago', '3 months ago', '2 years ago'])
})
