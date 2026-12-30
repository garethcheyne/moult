import { expect, test } from 'vitest'
import { manifest, next, roll, semver, unreleased } from './version.mjs'

const day = new Date(2027, 0, 5)

test('versions are the date, then a count for that day', () => {
  expect(next([], day)).toBe('2027.01.05.1')
  expect(next(['v2027.01.05.9', 'v2027.01.05.10', 'v2026.12.30.44', 'other'], day)).toBe('2027.01.05.11')
  expect(next(['v2027.01.06.2'], day)).toBe('2027.01.06.3')
})

test('Tauri gets the same four numbers', () => {
  expect(semver('2027.01.05.11')).toBe('2027.1.5+11')
})

test('the changelog gives the notes, then starts again', () => {
  const log = '# Changelog\n\n## [Unreleased]\n\n### New\n- One\n\n## [2026.12.30.1]\n\n- Old\n'
  expect(unreleased(log)).toBe('### New\n- One')
  const after = roll(log, '2027.01.05.1')
  expect(unreleased(after)).toBe('')
  expect(after).toContain('## [2027.01.05.1]\n\n### New\n- One\n\n## [2026.12.30.1]')
})

test('the update file points at the installer of its own release', () => {
  const m = manifest({ version: '2027.01.05.1', repo: 'a/b', notes: '- One', signature: 'sig\n', date: day })
  expect(m.version).toBe('2027.1.5+1')
  expect(m.platforms['windows-x86_64']).toEqual({ signature: 'sig', url: 'https://github.com/a/b/releases/download/v2027.01.05.1/Moult_2027.01.05.1_x64-setup.exe' })
})
