import { useState } from 'react'
import { ago, canAdd, easy, groups, size, total, type Item } from '../model'
import { Named, Table, actionColumn, labelColumn, sizeColumn, type Column } from '../parts/Table'
import type { Ctx } from '../parts/ui'

const THREE_MONTHS = 91 * 86_400_000
const FIRST = 6

export function CachesPage({ items, scanning, roots, selected, toggleItems, setItems, reveal, menu }: { items: Item[]; scanning: boolean; roots: string[] } & Ctx) {
  const [query, setQuery] = useState('')
  const [old, setOld] = useState(false)
  const q = query.trim().toLowerCase()
  const shown = items.filter((i) =>
    `${i.group} ${i.name} ${i.note}`.toLowerCase().includes(q) && (!old || (i.lastActive !== null && Date.now() - i.lastActive > THREE_MONTHS)))
  const shared = items.filter((i) => i.shared).reduce((n, i) => n + i.bytes, 0)
  const name: Column<Item> = {
    title: 'Name', sort: (i) => i.name.toLowerCase(),
    cell: (i) => <Named name={i.name} notes={[
      i.note,
      i.shared && 'shared with the pnpm store, so removing it frees little',
      i.unreadable > 0 && `${i.unreadable} folder${i.unreadable > 1 ? 's' : ''} couldn’t be read`,
    ]} />,
  }
  const used: Column<Item> = { title: 'Last active', width: 128, extra: true, sort: (i) => i.lastActive ?? 0, cell: (i) => (i.lastActive !== null ? ago(i.lastActive) : '') }
  const rest = [
    sizeColumn<Item>((i) => i.bytes, (i) => i.shared),
    actionColumn<Item>((i) => i.path && <button aria-label={`Show ${i.name} in Explorer`} onClick={() => reveal(i.path!)}>Show</button>),
  ]
  return (
    <div>
      <div className="top">
        <h2>Caches and build output, {size(total(items))}</h2>
        <input type="search" aria-label="Search caches" placeholder="Search projects and caches" value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <div className="picker">
        <label className="check"><input type="checkbox" checked={old} onChange={(e) => setOld(e.target.checked)} />Show only what’s been unused for 3 months or more</label>
      </div>
      {shared > 0 && <p className="note group">{size(shared)} of node_modules is shared with the pnpm store. It’s counted once, under pnpm store.</p>}
      {groups(shown).map((g) => {
        const can = g.items.filter(easy)
        const all = can.length > 0 && can.every((i) => selected.has(i.id))
        return (
          <section className="group" key={g.id}>
            <header>
              <h2>{g.name} <span className="dim">{size(g.bytes)}</span></h2>
              {can.length > 0 && <button onClick={() => toggleItems(can)}>{all ? 'Unselect all' : `Select all that can go, ${size(total(can))}`}</button>}
            </header>
            <Table label={g.name} rows={[...g.items].sort((a, b) => b.bytes - a.bytes)} id={(i) => i.id} first={FIRST}
              columns={g.items.some((i) => i.area === 'build') ? [name, labelColumn<Item>((i) => i.safety), used, ...rest] : [name, labelColumn<Item>((i) => i.safety), ...rest]}
              check={{ name: (i) => i.name, on: (i) => selected.has(i.id), locked: (i) => (canAdd(i) ? undefined : i.safety === 'keep' ? 'In use, so Moult leaves it alone' : 'Right-click it to delete it by itself'), set: setItems }}
              onMenu={(e, i) => { if (i.path && !i.name.startsWith('Temp')) menu(e, { path: i.path, name: i.name, bytes: i.bytes, folder: true, item: i }) }} />
          </section>
        )
      })}
      {!shown.length && (
        <p className="note group">
          {scanning ? 'Looking for caches…' : items.length ? 'No caches match. Clear the search or the filter.' : roots.length ? 'No developer caches on this drive.' : 'Choose your project folders to find build output.'}
        </p>
      )}
    </div>
  )
}
