import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { LABEL, byKind, canAdd, easy, gains, groups, nameOf, onDrive, sameDisk, size, total, type Device, type Docker, type Drive, type Item, type Kind, type Look } from '../model'
import { Dial } from '../parts/Dial'
import { Sunburst, type Slice } from '../parts/Sunburst'
import { Dot } from '../parts/ui'
import { span } from './Tidy'

type Glance = Omit<Look, 'docker'>
type Checked = { state: 'busy' | 'done' | 'failed'; look?: Glance; error?: string }

/** Asks every server for its disks once the dashboard is open, and keeps the answers. */
export function useServers(open: boolean, devices: Device[]) {
  const [servers, setServers] = useState<Record<string, Checked>>({})
  const asked = useRef(new Set<string>())
  const check = useCallback((id: string) => {
    asked.current.add(id)
    // The last answer stays in view while it's asked again.
    setServers((s) => ({ ...s, [id]: { ...s[id], state: 'busy' } }))
    invoke<Glance>('check_device', { id }).then(
      (look) => setServers((s) => ({ ...s, [id]: { state: 'done', look } })),
      (e) => setServers((s) => ({ ...s, [id]: { state: 'failed', error: String(e) } })),
    )
  }, [])
  useEffect(() => {
    if (open) for (const d of devices) if (!asked.current.has(d.id)) check(d.id)
  }, [open, devices, check])
  return { servers, check }
}

type Props = {
  drives: Drive[]; items: Item[]; docker: Docker | null; scanning: boolean
  devices: Device[]; servers: Record<string, Checked>; check: (id: string) => void
  /** Build folders in projects untouched for this many months. */
  old: Item[]; months: number; openTidy: () => void
  openDrive: (name: string) => void; openCaches: () => void; openDocker: () => void; openServer: (id: string) => void; addServer: () => void
}

/** What can go, by how it comes back, then by kind of folder, then the largest of each. */
function toShed(items: Item[]): Slice {
  const slice = (id: string, name: string, kind: Kind, bytes: number, children: Slice[]): Slice => ({ id, name, kind, bytes, children, selected: false })
  return slice('all', 'You can shed', 'other', total(items), byKind(items).map(({ kind, bytes }) =>
    slice(kind, LABEL[kind], kind, bytes, groups(items.filter((i) => i.safety === kind)).map((g) =>
      slice(`${kind}/${g.id}`, g.name, kind, g.bytes, g.children.slice(0, 12).map((c) => slice(`${kind}/${c.id}`, nameOf(c.name), kind, c.bytes, [])))))))
}

/** Every drive and server at a glance. */
export function DashboardPage({ drives, items, docker, scanning, devices, servers, check, old, months, openTidy, openCaches, openDrive, openDocker, openServer, addServer }: Props) {
  const here = drives.filter((d) => d.kind !== 'network')
  const mounts = sameDisk(drives.filter((d) => d.kind === 'network'))
  const ready = useMemo(() => items.filter((i) => easy(i) && canAdd(i)), [items])
  const files = useMemo(() => ready.filter((i) => i.area !== 'docker'), [ready])
  const map = useMemo(() => toShed(files), [files])
  const inside = gains(ready).docker
  const trapped = items.find((i) => i.safety === 'compact')
  const on = Object.fromEntries(here.map((d) => [d.name, total(onDrive(files, d.name))]))
  const main = [...here].sort((a, b) => on[b.name] - on[a.name])[0]
  return (
    <div className="home">
      <section className="hero">
        <div>
          <h2>{scanning ? 'So far, you can shed' : map.bytes ? 'You can shed' : 'Nothing to shed'}</h2>
          <p className="big num">{size(map.bytes)}</p>
          <p className="dim">{scanning ? 'Still looking through this PC…' : map.bytes ? `All of it rebuilds itself or downloads again.${groups(files)[0].name === 'node_modules' ? ' It’s always node_modules.' : ''}` : 'No caches or build folders were found on this PC.'}</p>
          <div className="ways">
            {map.bytes > 0 && <Way kind="rebuild" name="Dev caches and build folders" bytes={map.bytes} go={openCaches} />}
            {old.length > 0 && <Way kind="rebuild" name={`Of that, in projects untouched for ${span(months)}`} bytes={total(old)} go={openTidy} />}
            {trapped && <Way kind="compact" name="Docker’s disk, by compacting it" bytes={trapped.bytes} go={openDocker} />}
            {inside > 0 && <Way kind="download" name="Unused inside Docker" bytes={inside} go={openDocker} />}
          </div>
          {docker?.state === 'notRunning' && <p className="dim">Docker isn’t running, so what’s inside it isn’t counted.</p>}
        </div>
        {map.bytes > 0
          ? <Sunburst root={map} focus="all" summary={`in ${files.length} places`} onBack={() => {}} onPick={openCaches} onMenu={(e) => e.preventDefault()} />
          : main && <Dial used={main.total - main.free} total={main.total} />}
      </section>
      <section>
        <h2>Disks in this PC</h2>
        <div className="tiles">
          {here.map((d) => (
            <button className="tile" key={d.name} onClick={() => openDrive(d.name)}>
              <Dial used={d.total - d.free} total={d.total} go={on[d.name]} />
              <Room name={d.name} label={d.label || (d.kind === 'removable' ? 'USB' : '')} total={d.total} free={d.free}>{on[d.name] > 0 && <small className="can">{size(on[d.name])} can go</small>}</Room>
            </button>
          ))}
        </div>
      </section>
      {mounts.length > 0 && (
        <section>
          <h2>Mounted from the network</h2>
          <div className="tiles">
            {mounts.map((same) => {
              const [d] = same
              const dial = <Dial used={d.total - d.free} total={d.total} />
              return same.length === 1
                ? <button className="tile" key={d.name} onClick={() => openDrive(d.name)}>{dial}<Room name={d.name} label={d.label} total={d.total} free={d.free} /></button>
                : (
                  <div className="tile wide" key={d.name}>
                    {dial}
                    <Room name={`${same.length} mounts on one disk`} total={d.total} free={d.free}>
                      <span className="letters">{same.map((m) => <button key={m.name} onClick={() => openDrive(m.name)}><b>{m.name}</b> {m.label}</button>)}</span>
                    </Room>
                  </div>
                )
            })}
          </div>
        </section>
      )}
      <section>
        <div className="top"><h2>Servers</h2><button onClick={addServer}>Add a server…</button></div>
        {!devices.length && <p className="note">Add a server you can reach over SSH, and its disks show here too.</p>}
        <div className="tiles">
          {devices.map((d) => <ServerTile key={d.id} device={d} checked={servers[d.id]} ask={() => check(d.id)} open={() => openServer(d.id)} />)}
        </div>
      </section>
    </div>
  )
}

const SHOWN = 4
function ServerTile({ device, checked, ask, open }: { device: Device; checked?: Checked; ask: () => void; open: () => void }) {
  const look = checked?.look
  // The fullest first, as those need a look soonest.
  const disks = [...(look?.disks ?? [])].sort((a, b) => b.used / b.total - a.used / a.total)
  const more = disks.length - SHOWN
  return (
    <div className="tile server">
      <div className="top">
        <div><h3>{device.name}</h3><small className="dim">{look?.system ?? `${device.user} at ${device.host}`}</small></div>
        <button aria-label={`Open ${device.name}`} onClick={open}>Open</button>
      </div>
      {!checked && <><p className="dim">Not connected yet.</p><button className="start" onClick={ask}>Connect</button></>}
      {!look && checked?.state === 'busy' && <p className="dim" role="status">Connecting…</p>}
      {checked?.state === 'failed' && <><p role="alert">{checked.error}</p><button className="start" onClick={ask}>Try again</button></>}
      {disks.length > 0 && (
        <ul className="dials">
          {disks.slice(0, SHOWN).map((k) => (
            <li key={k.path} title={`${k.path}, ${size(k.free)} free of ${size(k.total)}`}>
              <Dial small used={k.used} total={k.used + k.free} />
              <b>{k.path === '/' ? '/' : nameOf(k.path)}</b>
              <small className="dim">{size(k.free)} free</small>
            </li>
          ))}
        </ul>
      )}
      {more > 0 && <small className="dim">And {more} more disk{more > 1 ? 's' : ''}, less full than these</small>}
    </div>
  )
}

const Way = ({ kind, name, bytes, go }: { kind: Kind; name: string; bytes: number; go: () => void }) => (
  <button onClick={go}><span><Dot kind={kind} />{name}</span><span className="num">{size(bytes)}</span></button>
)

const Room = ({ name, label, total, free, children }: { name: string; label?: string; total: number; free: number; children?: ReactNode }) => (
  <span className="room">
    <span className="line"><b>{name}</b><small className="dim">{label}</small></span>
    {total > 0
      ? <><span className="num">{size(free)} free</span><small className="dim">of {size(total)}{free / total <= 0.1 && <b className="tight">Nearly full</b>}</small></>
      : <small className="dim">Not connected</small>}
    {children}
  </span>
)
