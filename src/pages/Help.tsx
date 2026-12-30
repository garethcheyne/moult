import { invoke } from '../issues'
import { useState, type ReactNode } from 'react'
import { LABEL, shown, type Safety } from '../model'
import { Label } from '../parts/ui'
import type { Updates } from '../updates'

export type HelpTab = 'guide' | 'about'
export const HELP_TABS: [HelpTab, string][] = [['guide', 'Guide'], ['about', 'About']]

type AboutProps = { updates: Updates; onUpdate: () => void }
export function HelpPage({ tab, ...about }: { tab: HelpTab } & AboutProps) {
  return tab === 'guide' ? <Guide /> : <About {...about} />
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
    <li>Open <b>Dev caches</b>, or <b>Old projects</b> for the ones you’ve stopped working on.</li>
    <li>Choose <b>Select everything that rebuilds</b> at the bottom, or tick what you want.</li>
    <li>Choose <b>Review and clean</b>, check the list, then delete.</li>
  </ol>],
  ['Folders and biggest files', <>
    <p>Click a folder in the tree or on the map to go into it. Right-click anything to open it, copy its path or delete it.</p>
    <p>In Biggest files, tick the ones you don’t need. Hold Shift to tick a range, and click a column heading to sort.</p>
  </>],
  ['Folders Moult doesn’t know', <>
    <p>Moult knows the usual build folders and caches. If yours is missing, right-click it in Folders and choose <b>Treat as build folder</b>, or add its name in <b>Settings</b> to find it in every project.</p>
    <p>A name you add must be ignored by Git before Moult offers to clean it. Anything committed to Git always stays “Check first”.</p>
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
  ['Removing users', <p><b>User profiles</b>, under Other tools, removes people who no longer use this PC. Windows does the removing, so its own records go too. It opens a separate window, because it needs an administrator. Anyone signed in, or used by a Windows service, can’t be removed. A work account itself stays with your company.</p>],
  ['Watching in the background', <>
    <p>Turn it on in <b>Settings</b>, under Watching. Moult then starts with Windows as an icon by the clock, with no window, and tells you when space runs low, a drive fills quickly, or Docker and old projects have something to clear. It never deletes anything by itself.</p>
    <p>Closing the window leaves the icon there. Right-click it to check now, pause for a day or quit.</p>
  </>],
  ['Docker', <p>Removing images or build cache frees space inside Docker’s virtual disk, not in Windows. Remove what you don’t need, then <b>Compact</b> once. Docker stops while that runs, and Moult starts it and your containers again afterwards. Containers started with <code>--rm</code> are deleted when they stop, so Moult names them first.</p>],
  ['Servers', <>
    <p>Add any server you can reach over SSH. You sign in once with a password or key file, which isn’t saved. Moult then adds a key of its own to that account and uses that.</p>
    <p>The key can do whatever that account can do, so use an account you’re happy with. Removing the server from Moult takes the key off again.</p>
    <p>Moult only looks until you choose <b>Allow cleaning</b> on that server. You can then tick caches or files, or right-click a folder. Moult shows the exact commands and asks for the server’s name before it deletes, and nothing comes back afterwards.</p>
    <p>It refuses system folders, databases, container storage, keys, other disks, and anything a program has open. An account that isn’t the administrator can’t see what other people’s programs have open. Proxmox hosts, storage boxes and macOS stay view only.</p>
  </>],
  ['When something goes wrong', <p>Turn on <b>Write down problems</b> in <b>Settings</b>, under General, and carry on as usual. After it happens again, choose <b>Save as a zip</b> there and attach the file to your report. Nothing is written until you turn it on, and Moult never sends it anywhere.</p>],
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
        <p role="status">{u.news ? `Moult ${shown(u.news.version)} is ready.` : u.checking ? 'Looking for updates…' : u.checked ? 'You have the newest version.' : 'Moult hasn’t looked for updates yet. You can have it look at every start, in Settings.'}</p>
        {u.news ? <button className="go" onClick={onUpdate}>See what’s new…</button> : <button disabled={u.checking} onClick={() => void u.check()}>Check for updates</button>}
      </div>
      {u.error && <p className="note" role="alert">{u.error}</p>}
      <h2 className="group">Your privacy</h2>
      <p>Moult has no account, no tracking and no server of its own. It goes online only to look for updates on GitHub, to ask your Git remotes what they have, to push when you say so, and to reach servers you add. The tools it runs to clean up may go online themselves.</p>
      <p>Your settings are in {u.portable ? 'the “Moult data” folder beside Moult' : <code>%APPDATA%\local.moult.desktop</code>}. Keys for servers are kept there too, encrypted for your Windows account{u.portable && ', so on another PC you add them again'}.</p>
      <h2 className="group">Licence</h2>
      <p>© 2026 err403.com. Moult is open source under the MIT licence: you may use, change and share it, as long as you keep the licence with it.</p>
      <p>It comes without any warranty, so check what you delete and keep backups. The full licence is in LICENSE.txt, where Moult is installed.</p>
      <p>It’s built with other free, open source software, mostly under the MIT and Apache licences. Those are in THIRD-PARTY-LICENCES.txt beside it.</p>
    </div>
  )
}
