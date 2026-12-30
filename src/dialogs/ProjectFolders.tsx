import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { Dialog } from '../parts/ui'

/** Chooses the folders to search for projects. */
export function ProjectFolders({ roots, onClose, onSave }: { roots: string[]; onClose: () => void; onSave: (r: string[]) => void }) {
  const [list, setList] = useState(roots)
  const add = async () => {
    const p = await invoke<string | null>('pick_folder')
    if (p) setList((l) => (l.includes(p) ? l : [...l, p]))
  }
  return (
    <Dialog title="Project folders" onClose={onClose}>
      <p>Moult searches these folders, and everything inside them, for build output and installed packages.</p>
      <div>
        {list.map((r) => (
          <div className="row two" key={r}>
            <code>{r}</code>
            <button aria-label={`Remove ${r}`} onClick={() => setList(list.filter((x) => x !== r))}>Remove</button>
          </div>
        ))}
        {!list.length && <p className="dim">No folders yet.</p>}
      </div>
      <button onClick={add}>Add a folder</button>
      <div className="act">
        <button className="plain" onClick={onClose}>Cancel</button>
        <button className="go" onClick={() => onSave(list)}>Save and scan</button>
      </div>
    </Dialog>
  )
}
