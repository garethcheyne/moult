import { useEffect, useMemo, useRef, useState } from 'react'
import { size, type Node } from './model'

const RADII = [128, 206, 262, 304]
const TURN = Math.PI * 2
type Slot = { node: Node; a: number; b: number; depth: number }
type View = { a: number; b: number; depth: number }

/** Where every node sits: a share of the full circle, and its ring. */
function layout(root: Node): Slot[] {
  const out: Slot[] = []
  const go = (node: Node, a: number, b: number, depth: number) => {
    out.push({ node, a, b, depth })
    let x = a
    for (const c of node.children) {
      const w = node.bytes ? ((b - a) * c.bytes) / node.bytes : 0
      if (w > 0) go(c, x, x + w, depth + 1)
      x += w
    }
  }
  go(root, 0, 1, 0)
  return out
}

const radius = (y: number) => {
  const v = Math.max(0, Math.min(3, y))
  const i = Math.min(2, Math.floor(v))
  return RADII[i] + (RADII[i + 1] - RADII[i]) * (v - i)
}
const point = (r: number, t: number) => `${(320 + r * Math.sin(t)).toFixed(2)},${(320 - r * Math.cos(t)).toFixed(2)}`

export function Sunburst(p: { root: Node; path: Node[]; summary: string; selected: (n: Node) => boolean; onPick: (n: Node) => void }) {
  const focus = p.path[p.path.length - 1]
  const slots = useMemo(() => layout(p.root), [p.root])
  const slot = slots.find((s) => s.node.id === focus.id) ?? slots[0]
  const target: View = { a: slot.a, b: slot.b, depth: slot.depth }
  const [view, setView] = useState(target)
  const current = useRef(view)
  const shown = useRef(focus.id)

  useEffect(() => {
    const set = (v: View) => setView((current.current = v))
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches
    // Animate only when moving to another folder, not while sizes stream in.
    if (still || shown.current === focus.id) return set(target)
    shown.current = focus.id
    const from = current.current
    const start = performance.now()
    let frame = requestAnimationFrame(function step(now) {
      const t = Math.min(1, Math.max(0, (now - start) / 480))
      const k = 1 - (1 - t) ** 3
      const mix = (x: number, y: number) => x + (y - x) * k
      set({ a: mix(from.a, target.a), b: mix(from.b, target.b), depth: mix(from.depth, target.depth) })
      if (t < 1) frame = requestAnimationFrame(step)
    })
    return () => cancelAnimationFrame(frame)
  }, [focus.id, target.a, target.b, target.depth])

  const width = view.b - view.a || 1
  const arcs = slots.flatMap(({ node, a, b, depth }) => {
    const y = depth - view.depth - 1
    const from = Math.max(0, (a - view.a) / width) * TURN
    const to = Math.min(1, (b - view.a) / width) * TURN
    const r0 = radius(y)
    const r1 = radius(y + 1) - 3
    if (depth === 0 || to - from < 0.006 || y <= -1 || y >= 3 || r1 <= r0 + 1) return []
    const end = Math.min(to - 0.004, from + TURN - 0.012)
    const large = end - from > Math.PI ? 1 : 0
    const mid = (from + end) / 2
    const flip = mid > TURN / 4 && mid < (TURN * 3) / 4
    const r = (r0 + r1) / 2 + (flip ? 6 : -6)
    const label = (end - from) * r > node.name.length * 9 + 14
    const id = `arc-${node.id.replace(/[^\w-]/g, '_')}`
    const on = p.selected(node)
    return (
      <g key={node.id}>
        <path
          className={node.id === 'rest' ? 'arc' : 'arc live'}
          d={`M${point(r0, from)}A${r0} ${r0} 0 ${large} 1 ${point(r0, end)}L${point(r1, end)}A${r1} ${r1} 0 ${large} 0 ${point(r1, from)}Z`}
          fill={`var(--${node.safety})`}
          fillOpacity={1 - Math.max(0, y) * 0.17}
          stroke={on ? 'var(--ink)' : undefined}
          strokeWidth={on ? 4 : undefined}
          onClick={node.id === 'rest' ? undefined : () => p.onPick(node)}
        >
          <title>{`${node.name}, ${size(node.bytes)}`}</title>
        </path>
        {label && (
          <>
            <path id={id} fill="none" d={`M${point(r, flip ? end : from)}A${r} ${r} 0 ${large} ${flip ? 0 : 1} ${point(r, flip ? from : end)}`} />
            <text className={node.safety === 'keep' ? 'light' : undefined} textAnchor="middle">
              <textPath href={`#${id}`} startOffset="50%">{node.name}</textPath>
            </text>
          </>
        )}
      </g>
    )
  })
  const parent = p.path[p.path.length - 2]
  return (
    <svg className="sunburst" viewBox="0 0 640 640" role="img" aria-label={`Map of ${focus.name}. The list beside it shows the same items.`}>
      {arcs}
      <g className={parent ? 'hub live' : 'hub'} onClick={parent && (() => p.onPick(parent))}>
        <circle cx="320" cy="320" r="120" />
        <text x="320" y="284" textAnchor="middle" className="dim">{focus.name}</text>
        <text x="320" y="332" textAnchor="middle" className="big">{size(focus.bytes)}</text>
        <text x="320" y="360" textAnchor="middle" className="dim">{p.summary}</text>
        {parent && <text x="320" y="396" textAnchor="middle" className="back">Back to {parent.name}</text>}
      </g>
    </svg>
  )
}
