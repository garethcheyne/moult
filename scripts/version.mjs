// Versions are yyyy.mm.dd.build, such as 2026.12.30.1. Tauri and Cargo only take three numbers, so
// they get 2026.12.30+1: the same four numbers, which the updater and Windows both put in order.
// The release workflow runs this: node scripts/version.mjs plan | notes | roll | check | manifest
import { execFileSync } from 'node:child_process'
import { createHash, createPublicKey, verify } from 'node:crypto'
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const FORM = /^v?(\d{4})\.(\d{2})\.(\d{2})\.(\d+)$/
const parse = (v) => FORM.exec(v)?.slice(1).map(Number)
const order = (a, b) => a.map((n, i) => n - b[i]).find((n) => n) ?? 0
const two = (n) => String(n).padStart(2, '0')

/** The version after every tag so far. Never goes back, even if a tag has a later date. */
export function next(tags, today) {
  const last = tags.map(parse).filter(Boolean).sort(order).at(-1)
  const [y, m, d] = [today.getFullYear(), today.getMonth() + 1, today.getDate()]
  const [year, month, day, build] = last && order(last, [y, m, d, 0]) > 0 ? [last[0], last[1], last[2], last[3] + 1] : [y, m, d, 1]
  return `${year}.${two(month)}.${two(day)}.${build}`
}

export function semver(version) {
  const [y, m, d, build] = parse(version)
  return `${y}.${m}.${d}+${build}`
}

const HEAD = '## [Unreleased]'
/** What CHANGELOG.md says under Unreleased. */
export function unreleased(log) {
  const lines = log.split(/\r?\n/)
  const from = lines.indexOf(HEAD)
  if (from < 0) return ''
  const rest = lines.slice(from + 1)
  const to = rest.findIndex((l) => l.startsWith('## '))
  return rest.slice(0, to < 0 ? undefined : to).join('\n').trim()
}

/** Gives the unreleased changes their version, and starts a new empty list. */
export const roll = (log, version) => log.replace(HEAD, () => `${HEAD}\n\n## [${version}]`)

/** What installed copies read to find an update. */
export const manifest = ({ version, repo, notes, signature, date }) => ({
  version: semver(version),
  notes,
  pub_date: date.toISOString(),
  platforms: { 'windows-x86_64': { signature: signature.trim(), url: `https://github.com/${repo}/releases/download/v${version}/${installer(version)}` } },
})
export const installer = (version) => `Moult_${version}_x64-setup.exe`

/** Whether installed copies would accept this file: signed with Moult's key, for this version.
    `signature` and `key` are minisign's, in base64, as Tauri writes them. */
export function accepted({ file, signature, key, version }) {
  const lines = (text) => Buffer.from(text, 'base64').toString().split(/\r?\n/)
  const [pub, sig] = [lines(key)[1], lines(signature)[1]].map((l) => Buffer.from(l, 'base64'))
  const [, , trusted, whole] = lines(signature)
  const comment = trusted.replace('trusted comment: ', '')
  // Two letters for the kind, eight bytes naming the key, then the key or signature itself.
  const raw = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), pub.subarray(10)])
  const by = createPublicKey({ key: raw, format: 'der', type: 'spki' })
  const hash = createHash('blake2b512').update(file).digest()
  return sig.subarray(0, 2).toString() === 'ED'
    && sig.subarray(2, 10).equals(pub.subarray(2, 10))
    && verify(null, hash, by, sig.subarray(10))
    && verify(null, Buffer.concat([sig.subarray(10), Buffer.from(comment)]), by, Buffer.from(whole, 'base64'))
    && comment.split('\t').includes(`version:${semver(version)}`)
}

function main([task, version, folder]) {
  const log = readFileSync('CHANGELOG.md', 'utf8')
  const notes = unreleased(log)
  if (task === 'plan') {
    if (!notes) throw new Error('CHANGELOG.md has nothing under Unreleased. Say what changed, then release.')
    const v = next(execFileSync('git', ['tag', '--list', 'v*'], { encoding: 'utf8' }).split(/\s+/), new Date())
    const out = `version=${v}\nsemver=${semver(v)}\ninstaller=${installer(v)}\nportable=Moult_${v}_x64-portable\n`
    process.stdout.write(out)
    if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, out)
  } else if (task === 'notes') process.stdout.write(`${notes}\n`)
  else if (task === 'roll') writeFileSync('CHANGELOG.md', roll(log, version))
  else if (task === 'check' || task === 'manifest') {
    const path = `${folder}/${installer(version)}`
    const signature = readFileSync(`${path}.sig`, 'utf8')
    const key = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).plugins.updater.pubkey
    if (!accepted({ file: readFileSync(path), signature, key, version })) throw new Error('Installed copies would refuse this signature.')
    if (task === 'check') return
    const repo = process.env.GITHUB_REPOSITORY
    writeFileSync(`${folder}/latest.json`, JSON.stringify(manifest({ version, repo, notes, signature, date: new Date() }), null, 2))
  } else throw new Error('Use plan, notes, roll, check or manifest.')
}
if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2))
