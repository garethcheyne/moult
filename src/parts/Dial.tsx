/** How full a disk is, as a ring. What can go is lifted off the end of what’s used. */
export function Dial({ used, total, go = 0, small }: { used: number; total: number; go?: number; small?: boolean }) {
  const pc = total ? Math.min(100, (100 * used) / total) : 0
  const lift = total ? Math.min(pc, (100 * go) / total) : 0
  const ring = (from: number, part: number) => ({ pathLength: 100, strokeDasharray: `${Math.max(0, part)} 100`, strokeDashoffset: -from, transform: 'rotate(-90 60 60)' })
  // Too thin to see is worse than a little too wide.
  const shed = lift > 0 ? Math.max(lift, 1.2) : 0
  return (
    <svg className={`dial${pc >= 90 ? ' tight' : ''}${small ? ' small' : ''}`} viewBox="0 0 120 120" aria-hidden="true">
      <circle className="track" cx="60" cy="60" r="43" />
      <circle className="used" cx="60" cy="60" r="43" {...ring(0, pc - (shed ? shed + 0.8 : 0))} />
      {shed > 0 && <circle className="shed" cx="60" cy="60" r="49" {...ring(pc - shed, shed)} />}
      <text x="60" y="68" textAnchor="middle">{total ? `${Math.round(pc)}%` : '–'}</text>
    </svg>
  )
}
