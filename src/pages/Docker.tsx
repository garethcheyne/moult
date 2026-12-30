import { useState } from 'react'
import { Compact } from '../dialogs/Compact'
import { RemoveDocker } from '../dialogs/RemoveDocker'
import { ago, byHand, canAdd, easy, groups, size, total, type Docker, type Item } from '../model'
import { Named, Table, actionColumn, labelColumn, sizeColumn, type Column } from '../parts/Table'
import { Split, type Ctx } from '../parts/ui'

type Props = { docker: Docker | null; items: Item[]; onRemoved: (i: Item) => void; onCompacted: () => void } & Ctx

export function DockerPage({ docker, items, onRemoved, onCompacted, selected, toggleItems, setItems, busy }: Props) {
  const [removing, setRemoving] = useState<Item | null>(null)
  const [compacting, setCompacting] = useState(false)
  if (!docker) return <p className="note">Asking Docker what it’s using…</p>
  if (docker.state === 'notInstalled') return <p className="note">Docker isn’t installed on this PC.</p>
  if (docker.state === 'notRunning') {
    return (
      <p className="note">
        Docker isn’t running. Start it, then scan again to see what’s inside.
        {docker.diskBytes !== null && ` Its virtual disk takes up ${size(docker.diskBytes)}.`}
      </p>
    )
  }
  const trapped = items.find((i) => i.safety === 'compact')
  const compact = <button className="go" disabled={busy} onClick={() => setCompacting(true)}>Compact…</button>
  const columns: Column<Item>[] = [
    { title: 'Name', sort: (i) => i.name.toLowerCase(), cell: (i) => <Named name={i.name} notes={[i.lastActive !== null && `Stopped ${ago(i.lastActive)}`, i.note].filter((n) => n !== false)} /> },
    labelColumn((i) => i.safety),
    sizeColumn((i) => i.bytes),
    actionColumn((i) => byHand(i) && <button disabled={busy} aria-label={`Remove ${i.name}`} onClick={() => setRemoving(i)}>Remove…</button>),
  ]
  return (
    <div>
      <div className="top">
        <h2>{trapped ? `Docker is holding ${size(trapped.bytes)} it isn’t using` : `Docker is using ${size(total(items))}`}</h2>
        {trapped && compact}
      </div>
      {docker.unknown && <p className="note warn" role="alert">Docker is running, but didn’t say what it holds, so the list below is missing things. Scan again in a moment.</p>}
      <Split items={items} />
      {trapped && docker.diskBytes !== null && docker.usedBytes !== null && (
        <p className="note group">
          The virtual disk takes up {size(docker.diskBytes)}, but holds {size(docker.usedBytes)}. It doesn’t shrink by itself.
          Remove what you don’t need first, then compact once: Docker stops while that runs.
        </p>
      )}
      {!docker.diskPath && <p className="note group">This Docker engine isn’t Docker Desktop on this PC, so these sizes aren’t part of any drive here.</p>}
      {groups(items.filter((i) => i !== trapped)).map((g) => {
        const can = g.items.filter((i) => easy(i) && canAdd(i))
        const all = can.length > 0 && can.every((i) => selected.has(i.id))
        return (
          <section className="group" key={g.id}>
            <header>
              <h2>{g.name} <span className="dim">{size(g.bytes)}</span></h2>
              {can.length > 1 && <button onClick={() => toggleItems(can)}>{all ? 'Unselect all' : `Select all that can go, ${size(total(can))}`}</button>}
            </header>
            <Table label={g.name} rows={[...g.items].sort((a, b) => b.bytes - a.bytes)} id={(i) => i.id} first={10} columns={columns}
              check={{ name: (i) => i.name, on: (i) => selected.has(i.id), locked: (i) => (canAdd(i) ? undefined : byHand(i) ? 'Use its Remove button' : 'In use'), set: setItems }} />
          </section>
        )
      })}
      {removing && (
        <RemoveDocker item={removing} onClose={(gone) => {
          setRemoving(null)
          if (gone) onRemoved(removing)
        }} />
      )}
      {compacting && trapped && (
        <Compact bytes={trapped.bytes} onClose={(done) => {
          setCompacting(false)
          if (done) onCompacted()
        }} />
      )}
    </div>
  )
}
