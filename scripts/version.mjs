// Versions are yyyy.mm.dd.build, such as 2026.12.30.1. Tauri and Cargo only take three numbers, so
// they get 2026.12.30+1: the same four numbers, which the updater and Windows both put in order.
// The release workflow runs this: node scripts/version.mjs plan | notes | roll | manifest
import { execFileSync } from 'node:child_process'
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
  else if (task === 'manifest') {
    const signature = readFileSync(`${folder}/${installer(version)}.sig`, 'utf8')
    const repo = process.env.GITHUB_REPOSITORY
    writeFileSync(`${folder}/latest.json`, JSON.stringify(manifest({ version, repo, notes, signature, date: new Date() }), null, 2))
  } else throw new Error('Use plan, notes, roll or manifest.')
}
if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2))
