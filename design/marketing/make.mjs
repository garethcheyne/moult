// Remakes the screenshots and artwork: node design/marketing/make.mjs [folder to also copy them to]
// Needs Microsoft Edge. Uses mock.js, so nothing of this PC is in them.
import { spawn } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createServer } from 'vite'

const here = fileURLToPath(new URL('.', import.meta.url)), out = join(here, 'out')
mkdirSync(out, { recursive: true })
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const vite = await createServer({ root: join(here, '../..'), server: { port: 5198, strictPort: true }, logLevel: 'error' })
await vite.listen()
const profile = mkdtempSync(join(tmpdir(), 'moult-shots-'))
const edge = spawn(process.env.EDGE ?? 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  ['--headless=new', '--remote-debugging-port=9558', `--user-data-dir=${profile}`, '--no-first-run', '--hide-scrollbars', '--allow-file-access-from-files', 'about:blank'], { stdio: 'ignore' })
let page
for (let i = 0; i < 60 && !page; i++) {
  page = await fetch('http://127.0.0.1:9558/json').then((r) => r.json()).then((l) => l.find((p) => p.type === 'page')).catch(() => null)
  if (!page) await sleep(250)
}
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => (ws.onopen = r))
let id = 0
const waiting = new Map()
ws.onmessage = (e) => {
  const m = JSON.parse(e.data)
  if (m.id) waiting.get(m.id)?.(m.result ?? m.error)
  else if (m.method === 'Runtime.exceptionThrown') console.error('PAGE', m.params.exceptionDetails.exception?.description?.slice(0, 300))
}
const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })) })
const js = async (expression) => (await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })).result?.value
const view = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
const shot = async (name) => writeFileSync(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'))
const click = async (text) => {
  const ok = await js(`(() => { const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim().startsWith(${JSON.stringify(text)}) && !b.disabled); b?.click(); return !!b })()`)
  if (!ok) throw new Error(`No button “${text}”`)
  await sleep(700)
}
try {
  await send('Page.enable')
  await send('Runtime.enable')
  await view(1280, 800)
  const mock = await send('Page.addScriptToEvaluateOnNewDocument', { source: readFileSync(join(here, 'mock.js'), 'utf8') })
  await send('Page.navigate', { url: 'http://localhost:5198/' })
  await sleep(3500)
  await shot('dashboard')
  await click('C:'); await sleep(1200)
  await js(`(() => { const row = [...document.querySelectorAll('[role=treeitem]')].find((r) => r.innerText.startsWith('Dev')); row.querySelector('.name').click() })()`)
  await sleep(1500); await shot('folders')
  await click('Dev caches'); await shot('caches')
  await click('Old projects'); await click('Select all'); await shot('old-projects')
  await click('Review and clean'); await shot('review')
  await click('Cancel')
  await click('Docker'); await shot('docker')
  await click('Git'); await sleep(800); await shot('git')
  await send('Page.removeScriptToEvaluateOnNewDocument', { identifier: mock.identifier })
  for (const [name, w, h] of [['promo', 1400, 560], ['social', 1200, 630], ['square', 1080, 1080], ['icon', 128, 128]]) {
    await view(w, h)
    await send('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })
    await send('Page.navigate', { url: `${pathToFileURL(join(here, 'art.html'))}?${name}` })
    await sleep(1200)
    await shot(name)
  }
} finally {
  await send('Browser.close')
  await vite.close()
  await sleep(500)
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 })
}
const to = process.argv[2]
if (to) { mkdirSync(to, { recursive: true }); for (const f of readdirSync(out)) copyFileSync(join(out, f), join(to, f)) }
console.log(readdirSync(out).join(' '))
process.exit(0)
