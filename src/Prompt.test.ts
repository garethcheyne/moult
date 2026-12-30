import { expect, test } from 'vitest'
import { say } from './Prompt'

const GB = 2 ** 30
test('the prompt says what was found, and where to look', () => {
  expect(say({ kind: 'low', drive: 'C:', free: 18 * GB })).toMatchObject({ title: 'C: is nearly full', page: 'home' })
  const one = say({ kind: 'containers', count: 1, bytes: 0, days: 30 })
  expect([one.title, one.page, one.text.includes('holding')]).toEqual(['1 old container', 'docker', false])
  expect(say({ kind: 'builds', folders: 2, bytes: 3 * GB, months: 3 })).toMatchObject({ title: '3.0 GB of leftovers', page: 'tidy' })
})
