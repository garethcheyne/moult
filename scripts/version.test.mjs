import { expect, test } from 'vitest'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { accepted, manifest, next, roll, semver, unreleased } from './version.mjs'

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

test('a release is only made if installed copies would accept it', () => {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const id = Buffer.from('12345678')
  const b64 = (...parts) => Buffer.concat(parts.map((p) => Buffer.from(p))).toString('base64')
  const key = b64(`untrusted comment: x\n${b64('Ed', id, publicKey.export({ format: 'der', type: 'spki' }).subarray(12))}`)
  const file = Buffer.from('installer')
  const signed = (version) => {
    const sig = sign(null, createHash('blake2b512').update(file).digest(), privateKey)
    const comment = `timestamp:1\tfile:a.exe\tversion:${version}`
    return b64(`untrusted comment: x\n${b64('ED', id, sig)}\ntrusted comment: ${comment}\n${sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey).toString('base64')}\n`)
  }
  const good = { file, key, signature: signed('2027.1.5+1'), version: '2027.01.05.1' }
  expect(accepted(good)).toBe(true)
  expect(accepted({ ...good, version: '2027.01.05.2' })).toBe(false)
  expect(accepted({ ...good, file: Buffer.from('other') })).toBe(false)
  expect(accepted({ ...good, key: b64(`untrusted comment: x\n${b64('Ed', id, generateKeyPairSync('ed25519').publicKey.export({ format: 'der', type: 'spki' }).subarray(12))}`) })).toBe(false)
})
