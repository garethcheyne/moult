import { WORTH, ago, size, total, type Item } from '../model'
import { Named, Project, Table, labelColumn, sizeColumn } from '../parts/Table'
import type { Ctx } from '../parts/ui'

export type TidySettings = { on: boolean; months: number }
const CHOICES = [1, 3, 6, 12]
export const span = (months: number) => (months === 12 ? 'a year' : months === 1 ? 'a month' : `${months} months`)

/** Build folders in projects that have sat untouched, and whether to be reminded of them. */
export function TidyPage({ items, scanning, tidy, setTidy, portable, watching, selected, setItems, menu }: { items: Item[]; scanning: boolean; tidy: TidySettings; setTidy: (t: TidySettings) => void; portable: boolean; watching: boolean } & Ctx) {
  return (
    <div>
      <div className="panel tidy">
        <div className="top">
          <b>Projects untouched for</b>
          <div className="tabs" role="group" aria-label="Untouched for">
            {CHOICES.map((m) => <button key={m} aria-pressed={tidy.months === m} onClick={() => setTidy({ ...tidy, months: m })}>{span(m)}</button>)}
          </div>
        </div>
        {portable ? <p className="dim">Install Moult to have it check these when you sign in to Windows. The portable copy can’t, because it may move.</p> : <><label className="check"><input type="checkbox" checked={tidy.on} onChange={(e) => setTidy({ ...tidy, on: e.target.checked })} />{watching ? 'Watch for these in the background, and ask me about them' : 'Check when I sign in to Windows, and ask me about them'}</label>
        <p className="dim">{watching ? 'Moult looks while you’re away from the PC.' : 'The check runs quietly, a couple of minutes after you sign in.'} It asks at most once a week, and only about {size(WORTH)} or more. It never deletes anything by itself.</p></>}
      </div>
      <section className="group">
        <header><h2>{items.length ? `${size(total(items))} in ${items.length} old build folder${items.length > 1 ? 's' : ''}` : scanning ? 'Looking for old projects…' : 'Nothing old here'}</h2></header>
        {items.length > 0
          ? <Table label="Old build folders" rows={[...items].sort((a, b) => b.bytes - a.bytes)} id={(i) => i.id} first={25} columns={[
            { title: 'Project', sort: (i) => i.name.toLowerCase(), cell: (i) => <Named name={<Project name={i.name} />} notes={[i.group, i.note]} /> },
            labelColumn<Item>((i) => i.safety),
            { title: 'Last active', width: 128, extra: true, sort: (i) => i.lastActive ?? 0, cell: (i) => (i.lastActive !== null ? ago(i.lastActive) : '') },
            sizeColumn<Item>((i) => i.bytes),
          ]}
            check={{ name: (i) => `${i.group} in ${i.name}`, on: (i) => selected.has(i.id), locked: () => undefined, set: setItems }}
            onMenu={(e, i) => { if (i.path) menu(e, { path: i.path, name: i.name, bytes: i.bytes, folder: true, item: i }) }} />
          : !scanning && <p className="note">You’ve touched every project with build folders in the last {span(tidy.months).replace(/^a /, '')}. Impressive.</p>}
      </section>
    </div>
  )
}
