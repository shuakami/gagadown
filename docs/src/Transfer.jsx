import React, { memo, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Check, Disc3, Pause, Play, RotateCcw } from 'lucide-react'

// The simulation never requests a file. The displayed speed and the graph share one clock.
const total = 6.04 * 1024
const samples = 88
const lanes = 16
const history = [49, 53, 56, 45, 43, 56, 68, 65, 61, 66, 79, 81, 73, 58, 62,
  58, 49, 48, 56, 59, 70, 76, 71, 67, 75, 88, 89, 84, 74, 72, 74, 68, 63, 68,
  74, 75, 82, 74, 68, 67, 72, 80, 83, 70, 64, 62, 56, 59, 67, 66]
const period = history.length * 2
const stepMs = 250
const meanSpeed = history.reduce((sum, n) => sum + n, 0) / history.length
const span = samples - 1

function speed(tick) {
  const phase = ((tick % period) + period) % period
  const index = Math.floor(phase / 2)
  const t = phase / 2 - index
  const blend = t * t * (3 - 2 * t)
  return history[index] * (1 - blend) + history[(index + 1) % history.length] * blend
    + 2 * Math.sin(phase * 2 * Math.PI * 28 / period)
}

// Draw one extra period so the two ends of the loop match in both position
// and slope. Only the strip moves. The fixed mask turns it into rising bars.
const length = span + period + 2
const heights = Array.from({ length: length + 1 }, (_, i) => 145 - speed(i - 1) * 1.4)
const path = heights.reduce((d, y, i) => {
  if (!i) return 'M0 ' + y
  const x = i * 6
  const prev = heights[i - 1]
  const a = prev + (y - (heights[i - 2] ?? prev)) / 6
  const b = y - ((heights[i + 1] ?? y) - prev) / 6
  return d + ' C' + (x - 4) + ' ' + a + ' ' + (x - 2) + ' ' + b + ' ' + x + ' ' + y
}, '')
const area = path + ' V144 H0 Z'
const travel = [1, 1 + period].map(offset => ({
  transform: 'translate3d(' + (-100 * offset / length) + '%,0,0)',
}))

const Wave = memo(function Wave({ bars }) {
  const id = bars ? 'bars' : 'shade'
  return <svg className="wave" viewBox={'0 0 ' + length * 6 + ' 144'}
    style={{width: 100 * length / span + '%'}} preserveAspectRatio="none" aria-hidden>
    <defs>
      <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0%" stopColor="#f6f5ed" stopOpacity={bars ? .52 : .22}/>
        <stop offset="100%" stopColor="#f6f5ed" stopOpacity={bars ? .025 : 0}/>
      </linearGradient>
    </defs>
    <path d={area} fill={'url(#' + id + ')'}/>
    {!bars && <path d={path} fill="none" stroke="#eeeee9"
      vectorEffect="non-scaling-stroke" strokeWidth="1.6"/>}
  </svg>
})

function Signal({ zh, playing, onSample }) {
  const graph = useRef(null)
  const animations = useRef([])
  const [pointer, setPointer] = useState(null)
  const [reading, setReading] = useState(0)
  useLayoutEffect(() => {
    const tracks = Array.from(graph.current.querySelectorAll('.wave'), node => {
      const animation = node.animate(travel, { duration: period * stepMs, iterations: Infinity })
      animation.pause()
      animation.currentTime = 0
      return animation
    })
    animations.current = tracks
    return () => tracks.forEach(track => track.cancel())
  }, [])

  useEffect(() => {
    const tracks = animations.current
    if (!playing) return
    tracks.forEach(track => track.play())
    const sample = () => onSample(Math.floor(tracks[0].currentTime / stepMs))
    const timer = setInterval(sample, stepMs)
    return () => {
      clearInterval(timer)
      tracks.forEach(track => track.pause())
    }
  }, [playing, onSample])

  useLayoutEffect(() => {
    if (pointer === null) return
    const update = () => setReading(speed(animations.current[0].currentTime / stepMs + pointer * span))
    update()
    if (!playing) return
    const timer = setInterval(update, 80)
    return () => clearInterval(timer)
  }, [pointer, playing])

  function inspect(event) {
    const rect = event.currentTarget.getBoundingClientRect()
    setPointer(Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)))
  }
  const left = pointer * 100 + '%'
  return <div className="signal" ref={graph} onPointerMove={inspect} onPointerDown={inspect}
    onPointerCancel={() => setPointer(null)} onPointerLeave={() => setPointer(null)}
    role="img" aria-label={zh ? '模拟下载速度曲线' : 'Simulated transfer speed history'}>
    <div className="wave-window">
      <Wave bars={false}/>
      <div className="wave-bars"><Wave bars/></div>
    </div>
    {pointer !== null && <>
      <span className="guide" style={{left}}/>
      <span className="speed-tip" style={{left: 'clamp(46px, ' + left + ', 100% - 46px)'}}>
        {reading.toFixed(1)} MB/s
      </span>
    </>}
  </div>
}

export function Transfer({ zh, active }) {
  const [replay, setReplay] = useState(0)
  const [elapsed, setElapsed] = useState(0)
  const [paused, setPaused] = useState(() => matchMedia('(prefers-reduced-motion: reduce)').matches)
  const [visible, setVisible] = useState(() => !document.hidden)
  const tick = span + elapsed
  const bytes = Math.min(total, (replay ? 0 : 2.45 * 1024) + elapsed * meanSpeed * stepMs / 1000)
  const done = bytes >= total
  const running = !paused && !done
  useEffect(() => {
    const visibility = () => setVisible(!document.hidden)
    const motion = matchMedia('(prefers-reduced-motion: reduce)')
    const reduce = () => { if (motion.matches) setPaused(true) }
    document.addEventListener('visibilitychange', visibility)
    motion.addEventListener('change', reduce)
    return () => {
      document.removeEventListener('visibilitychange', visibility)
      motion.removeEventListener('change', reduce)
    }
  }, [])
  const ratio = bytes / total
  const seconds = Math.ceil((total - bytes) / meanSpeed)
  const duration = seconds > 59 ? Math.floor(seconds / 60) + 'm ' + seconds % 60 + 's' : seconds + 's'
  const action = done ? (zh ? '重新演示' : 'Replay demo')
    : paused ? (zh ? '继续演示' : 'Resume demo') : (zh ? '暂停演示' : 'Pause demo')
  const Toggle = done ? RotateCcw : paused ? Play : Pause
  const metrics = [
    [zh ? '下载速度' : 'Speed', running ? speed(tick).toFixed(1) : '0', 'MB/s'],
    [zh ? '连接数' : 'Connections', running ? lanes : 0, ''],
    [zh ? '剩余时间' : 'Time left', done ? (zh ? '已完成' : 'Done') : paused ? (zh ? '已暂停' : 'Paused') : duration, ''],
  ]
  return <div className="transfer">
    <div className="file-row">
      <Disc3 aria-hidden className="file-icon" size={30} strokeWidth={1.35}/>
      <div className="file-meta">
        <strong>ubuntu-26.04-desktop-amd64.iso</strong>
        <span>{(bytes / 1024).toFixed(2)} GB <span className="slash">/</span> 6.04 GB</span>
      </div>
      <span className="percentage">
        {done && <Check size={15}/>}
        {Math.floor(ratio * 100)}%
      </span>
      <button className="toggle" aria-label={action} title={action} onClick={() => {
        if (done) {
          setElapsed(0)
          setReplay(n => n + 1)
        }
        setPaused(running)
      }}>
        <Toggle key={action} size={done ? 16 : 14} fill={done ? 'none' : 'currentColor'} strokeWidth={done ? 1.9 : 1.4}/>
      </button>
    </div>
    <div className="progress" role="progressbar" aria-valuenow={Math.floor(ratio * 100)}
      aria-label={zh ? '演示进度' : 'Demo progress'}>
      {Array.from({ length: lanes }, (_, i) => {
        const skew = ((i * 7) % lanes - 7.5) / 8
        const filled = ratio + skew * ratio * (1 - ratio)
        return <span key={i}><i style={{transform: 'scaleX(' + filled + ')'}}/></span>
      })}
    </div>
    <Signal key={replay} zh={zh} playing={running && active && visible} onSample={setElapsed}/>
    <dl>
      {metrics.map(([label, value, suffix]) => (
        <div key={label}><dt>{label}</dt><dd>{value}{suffix && <small> {suffix}</small>}</dd></div>
      ))}
    </dl>
  </div>
}
