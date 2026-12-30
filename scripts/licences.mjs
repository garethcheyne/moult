// Collects the licences of everything that ships inside Moult: node scripts/licences.mjs
// Run it after adding or updating a dependency. The result is committed.
import { execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const found = []
const texts = []
const isText = (f) => /^(licen[cs]e|copying|notice|unlicense|ofl)/i.test(f) && !/\.(json|toml|js|rs)$/i.test(f)
function add(name, version, licence, dir) {
  const read = readdirSync(dir, { withFileTypes: true }).filter((f) => f.isFile() && isText(f.name))
    .map((f) => readFileSync(join(dir, f.name), 'utf8').replace(/\r/g, '').trim())
  const ids = read.map((t) => {
    const at = texts.indexOf(t)
    return at < 0 ? texts.push(t) - 1 : at
  })
  found.push({ name, version, licence: licence || 'See text', texts: ids })
}

// Rust: what the Windows app links to, leaving out build tools and tests.
const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'], { maxBuffer: 1 << 28 }))
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]))
const packages = new Map(meta.packages.map((p) => [p.id, p]))
const seen = new Set()
const walk = (id) => {
  if (seen.has(id)) return
  seen.add(id)
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) walk(d.pkg)
}
walk(meta.packages.find((p) => p.name === 'moult').id)
for (const id of seen) {
  const p = packages.get(id)
  if (p.source) add(p.name, p.version, p.license, dirname(p.manifest_path))
}

// JavaScript: the dependencies, what they need, and the icons built in from simple-icons.
const own = JSON.parse(readFileSync('package.json', 'utf8'))
const done = new Set()
const js = (name, from) => {
  let base = from
  while (!existsSync(join(base, 'node_modules', name))) {
    if (dirname(base) === base) return
    base = dirname(base)
  }
  const dir = realpathSync(join(base, 'node_modules', name))
  if (done.has(dir)) return
  done.add(dir)
  const p = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'))
  add(p.name, p.version, p.license, dir)
  for (const d of Object.keys(p.dependencies ?? {})) js(d, dir)
}
for (const d of [...Object.keys(own.dependencies), 'simple-icons']) js(d, process.cwd())

found.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version))
writeFileSync('src/licences.json', JSON.stringify({ parts: found, texts }))
const line = '='.repeat(78)
writeFileSync('THIRD-PARTY-LICENCES.txt', [
  'Open source software in Moult. Each part is under the licence named beside it.\n',
  ...found.map((f) => `${f.name} ${f.version}: ${f.licence}`),
  ...texts.map((t, i) => `\n${line}\n${found.filter((f) => f.texts.includes(i)).map((f) => f.name).join(', ')}\n${line}\n\n${t}`),
].join('\n') + '\n')
const bare = found.filter((f) => !f.texts.length)
console.log(`${found.length} parts, ${texts.length} texts, ${bare.length} without a text`)
console.log('without:', bare.map((f) => `${f.name} (${f.licence})`).join(', '))
console.log('kinds:', [...new Set(found.map((f) => f.licence))].join(' | '))
