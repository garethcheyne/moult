import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState, type ReactNode } from 'react'
import { LABEL, shown, type Safety } from '../model'
import { Label } from '../parts/ui'
import { Named, Table } from '../parts/Table'
import type { Updates } from '../updates'

export type HelpTab = 'guide' | 'about' | 'licences'
export const HELP_TABS: [HelpTab, string][] = [['guide', 'Guide'], ['about', 'About'], ['licences', 'Open source licences']]

type AboutProps = { updates: Updates; onUpdate: () => void }
export function HelpPage({ tab, ...about }: { tab: HelpTab } & AboutProps) {
  return tab === 'guide' ? <Guide /> : tab === 'about' ? <About {...about} /> : <Licences />
}

const MEANING: Record<Safety, string> = {
  rebuild: 'The next build or run makes it again, without a download.',
  download: 'It comes back when it’s needed, but has to be downloaded.',
  data: 'It may hold something you can’t get back. Moult never picks these for you.',
  keep: 'Something is using it, or it isn’t yours to delete.',
  compact: 'Empty space inside Docker’s virtual disk. Compacting gives it back to Windows.',
}

const TOPICS: [string, ReactNode][] = [
  ['Free up space quickly', <ol key="a">
    <li>Open a drive and choose <b>Dev caches</b>.</li>
    <li>Choose <b>Select everything that rebuilds</b> at the bottom, or tick what you want.</li>
    <li>Choose <b>Review and clean</b>, check the list, then delete.</li>
  </ol>],
  ['Folders and biggest files', <>
    <p>Click a folder in the tree or on the map to go into it. Right-click anything to open it, copy its path or delete it.</p>
    <p>In Biggest files, tick the ones you don’t need. Hold Shift to tick a range, and click a column heading to sort.</p>
  </>],
  ['Recycle Bin or delete for good', <>
    <p>Moving to the Recycle Bin can be undone, but the space isn’t free until the bin is emptied. Deleting for good can’t be undone.</p>
    <p>Cleaning caches and build files always deletes for good. USB drives have no Recycle Bin, and network drives are view only.</p>
  </>],
  ['What Moult won’t delete', <p>Windows, installed programs, your main profile folders, Docker’s own files, the inside of a Git repository, SSH keys and saved sign-ins. Each item is checked again just before it goes, and skipped if it changed.</p>],
  ['Git', <>
    <p>Moult asks each repository’s remote what it has. A repository is <b>in sync</b> only if every commit, branch and tag is there, and nothing is uncommitted or stashed.</p>
    <p>Files that Git ignores, such as <code>.env</code>, are never on the remote. Repositories with those are listed apart, so you can save them first. Pushing never forces, and never commits anything for you.</p>
  </>],
  ['Docker', <p>Removing images or build cache frees space inside Docker’s virtual disk, not in Windows. Remove what you don’t need, then <b>Compact</b> once. Docker stops while that runs, and Moult starts it and your containers again afterwards.</p>],
  ['Servers', <>
    <p>Add any server you can reach over SSH. You sign in once with a password or key file, which isn’t saved. Moult then adds a key of its own to that account and uses that.</p>
    <p>The key can do whatever that account can do, so use an account you’re happy with. Removing the server from Moult takes the key off again.</p>
    <p>Moult only looks until you choose <b>Allow cleaning</b> on that server. You can then tick caches or files, or right-click a folder. Moult shows the exact commands and asks for the server’s name before it deletes, and nothing comes back afterwards.</p>
    <p>It refuses system folders, databases, container storage, keys, other disks, and anything a program has open. An account that isn’t the administrator can’t see what other people’s programs have open. Proxmox hosts, storage boxes and macOS stay view only.</p>
  </>],
  ['Why the numbers may differ from Explorer', <p>Moult counts the space files take up on the disk. Files with several names count once, and online-only OneDrive files count as nothing. Folders that Windows keeps closed appear as “Protected by Windows”.</p>],
]

function Guide() {
  return (
    <div className="help">
      <h2>What the labels mean</h2>
      <dl>
        {(Object.keys(LABEL) as Safety[]).map((k) => <div key={k}><dt><Label kind={k} /></dt><dd>{MEANING[k]}</dd></div>)}
      </dl>
      <h2 className="group">How to</h2>
      {TOPICS.map(([title, text], i) => <details key={title} open={i === 0}><summary>{title}</summary><div>{text}</div></details>)}
    </div>
  )
}

function About({ updates: u, onUpdate }: AboutProps) {
  const [error, setError] = useState('')
  return (
    <div className="help">
      <h2>Moult {shown(u.version)}</h2>
      <p>Shows what is using your disk space, what is safe to remove, and what it costs to get back.</p>
      <p>Moult is free. If it saves you time or space, you can buy me a coffee. It opens in your browser.</p>
      <button className="coffee" onClick={() => invoke('buy_coffee').catch((e) => setError(String(e)))}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M4 9h13v7a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4zM17 10h1.5a3 3 0 0 1 0 6H17M8 2v3M13 2v3" /></svg>
        Buy me a coffee
      </button>
      {error && <p className="note" role="alert">Couldn’t open your browser: {error}</p>}
      <h2 className="group">Updates</h2>
      <div className="top">
        <p role="status">{u.news ? `Moult ${shown(u.news.version)} is ready.` : u.checking ? 'Looking for updates…' : u.checked ? 'You have the newest version.' : 'Moult hasn’t looked for updates yet.'}</p>
        {u.news ? <button className="go" onClick={onUpdate}>See what’s new…</button> : <button disabled={u.checking} onClick={() => void u.check()}>Check for updates</button>}
      </div>
      {u.error && <p className="note" role="alert">{u.error}</p>}
      <label className="check"><input type="checkbox" checked={u.auto} onChange={(e) => void u.choose(e.target.checked)} />Look for updates when Moult starts</label>
      <h2 className="group">Your privacy</h2>
      <p>Moult has no account, no tracking and no server of its own. It goes online only to look for updates on GitHub, to ask your Git remotes what they have, to push when you say so, and to reach servers you add. The tools it runs to clean up may go online themselves.</p>
      <p>Your settings are in <code>%APPDATA%\local.moult.desktop</code>. Keys for servers are kept there too, encrypted for your Windows account.</p>
      <h2 className="group">Licence</h2>
      <p>© 2026 err403.com. Moult is open source under the MIT licence: you may use, change and share it, as long as you keep the licence with it.</p>
      <p>It comes without any warranty, so check what you delete and keep backups. The full licence is in LICENSE.txt, where Moult is installed.</p>
      <p>It’s built with other open source software. Those parts keep their own licences, listed under Open source licences.</p>
    </div>
  )
}

type Part = { name: string; version: string; licence: string; texts: number[] }

function Licences() {
  const [list, setList] = useState<{ parts: Part[]; texts: string[] } | null>(null)
  const [query, setQuery] = useState('')
  // Large, so it's only loaded when someone looks.
  useEffect(() => void import('../licences.json').then((m) => setList(m.default)), [])
  if (!list) return <p className="note">Opening the list…</p>
  const q = query.trim().toLowerCase()
  const shown = list.parts.filter((p) => `${p.name} ${p.licence}`.toLowerCase().includes(q))
  return (
    <div>
      <div className="top">
        <h2>{list.parts.length} open source parts</h2>
        <input type="search" aria-label="Search parts" placeholder="Search names or licences" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <Table label="Open source parts" rows={shown} id={(p) => `${p.name} ${p.version}`} columns={[
        {
          title: 'Name', sort: (p) => p.name.toLowerCase(),
          cell: (p) => p.texts.length
            ? <details className="licence"><summary>{p.name}</summary>{p.texts.map((t) => <pre key={t}>{list.texts[t]}</pre>)}</details>
            : <Named name={p.name} notes={['It names its licence but includes no copy of it']} />,
        },
        { title: 'Version', width: 130, cell: (p) => p.version },
        { title: 'Licence', width: 260, sort: (p) => p.licence, cell: (p) => p.licence },
      ]} />
      {!shown.length && <p className="note">Nothing matches. Clear the search.</p>}
    </div>
  )
}
