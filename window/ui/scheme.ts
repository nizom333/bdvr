/**
 * Схема веток: этажи, места кубиков, камера и расстановка подписей. Раскладка и числа — из макета.
 * Мир в точках: x по ходу работы, y к зрителю, z вверх; на экран он ложится плоскими сдвигами
 * (`matrix`), без перспективы: с сотнями элементов 3D-преобразования тормозят.
 */
import type { Row, Step, View } from './core'

export type Name = Step['name']
export type FloorKey = 'task' | 'epic' | 'base' | 'release' | 'live'
export type Tone = 'agent' | 'program' | 'you' | 'mine' | 'hold' | 'wait' | 'done'

export const CUBE = 36
export const DEEP = 190
const LIFT = 20
const DROP = 50
const LANE = 44
const LANES = 4
const laneY = (lane: number) => (lane - 1.5) * LANE
/** Дорожка задачи по её номеру в очереди: соседние по очереди не встают друг перед другом. */
const ORDER = [1, 3, 0, 2]

/** Ветка шага: без общей ветки задача вливается сразу в основную. Одна для пути и схемы. */
export function branchOf(name: Name, shared: boolean): FloorKey {
  if (name === 'code' || name === 'check' || name === 'accept') return 'task'
  if (name === 'merge') return shared ? 'epic' : 'base'
  return name === 'review' || name === 'run' ? 'epic' : name
}

export interface Pad {
  /** `wait` — клетка тех, кто ещё не начат. */
  step: Name | 'wait'
  x: number
  w: number
}

export interface Floor {
  key: FloorKey
  steps: Name[]
  pads: Pad[]
  x: number
  w: number
  d: number
  z: number
}

/** `shared` — у очереди есть общая ветка; `crowd` — сколько точек нужно клетке, где кубиков много. */
export function floors(names: Name[], shared: boolean, crowd: Partial<Record<Name | 'wait', number>> = {}): Floor[] {
  const groups: { key: FloorKey; steps: Name[] }[] = []
  for (const name of names) {
    const key = branchOf(name, shared)
    if (groups.at(-1)?.key !== key) groups.push({ key, steps: [] })
    groups.at(-1)!.steps.push(name)
  }
  let x = 0
  return groups.map((group, i) => {
    const cells: Pad['step'][] = group.key === 'task' ? ['wait', ...group.steps] : group.steps
    const one = cells.length === 1
    let w = 9
    const pads = cells.map((step) => {
      const base = one ? 96 : step === 'wait' ? 86 : step === 'merge' ? 90 : 74
      const wide = Math.max(base, crowd[step] ?? 0)
      w += wide
      return { step, x: x + w - wide / 2, w: wide }
    })
    w += i < groups.length - 1 && !one ? 24 : 9
    const floor = { ...group, pads, x, w, d: DEEP, z: (groups.length - 1 - i) * DROP }
    x += w + 14
    return floor
  })
}

export interface Spot {
  floor: FloorKey
  pad: Pad['step']
  x: number
  y: number
  z: number
}

export interface Cube extends Spot {
  /** Насколько приподнят над этажом. */
  up: number
  id: string
  number: string
  title: string
  tone: Tone
  scale: number
  /** Подпись с названием; без неё — только номер на грани. */
  label: boolean
}

const OWN: Name[] = ['code', 'check', 'accept', 'merge']

function toneOf(row: Row): Tone {
  if (row.mark === 'done') return 'done'
  if (row.mark === 'yours') return 'you'
  if (row.paused) return 'hold'
  if (row.mark === 'own') return 'mine'
  if (row.mark !== 'works') return 'wait'
  return row.program || (row.step ?? 0) > 0 ? 'program' : 'agent'
}

/** Шаг всей очереди, на котором она сейчас: задачи тогда уже не по отдельности, а одной коробкой. */
function together(rows: Row[]): Name | undefined {
  const whole = rows[0]?.steps.filter((s) => !OWN.includes(s.name)) ?? []
  return (whole.find((s) => s.state === 'now' || s.state === 'you') ?? whole.findLast((s) => s.state === 'done'))?.name
}

const padOf = (row: Row): Pad['step'] => (row.step === null ? 'wait' : (OWN[row.step] ?? 'merge'))
/**
 * Ждущие, когда их больше двух, стоят через дорожку: на соседней передний кубик закрывает номер заднего.
 * Мест тогда пять; не хватило — четыре задачи и «+N».
 */
const SPREAD = [3, 1]
const WAIT_ALL = 5

/** Кубики в столбцах по четыре: у ждущих и сделанных они мельче и теснее. */
const PITCH = { calm: 34, busy: 40 }

export function place(names: Name[], rows: Row[], shared: boolean): { floors: Floor[]; cubes: Cube[]; box: Spot | null; rest: (Spot & { count: number }) | null } {
  const whole = together(rows)
  // Ждущий человека виден всегда, остальные — по порядку очереди.
  const waiting = rows.filter((r) => padOf(r) === 'wait').sort((a, b) => Number(toneOf(b) === 'you') - Number(toneOf(a) === 'you'))
  const folded = new Set(waiting.length > WAIT_ALL ? waiting.slice(WAIT_ALL - 1) : [])
  const spread = waiting.length > SPREAD.length
  const places = waiting.length - folded.size + (folded.size ? 1 : 0)
  /** Место `i`-го ждущего: от ближнего к клетке кода. */
  const seat = (i: number) => ({ col: Math.floor(i / SPREAD.length), lane: SPREAD[i % SPREAD.length]! })
  const seatX = (pad: Pad, col: number) => pad.x + ((Math.ceil(places / SPREAD.length) - 1) / 2 - col) * PITCH.calm
  const shown = rows.filter((r) => !folded.has(r))
  const columns = (pad: Pad['step']) => (pad === 'wait' && spread ? Math.ceil(places / SPREAD.length) : Math.ceil(shown.filter((r) => padOf(r) === pad).length / LANES))
  const calm = (pad: Pad['step']) => pad === 'wait' || pad === 'merge'
  const crowd: Partial<Record<Name | 'wait', number>> = {}
  if (!whole)
    for (const pad of new Set(shown.map(padOf))) {
      const cols = columns(pad)
      if (cols > 1) crowd[pad] = cols * (calm(pad) ? PITCH.calm : PITCH.busy) + 14
    }
  const all = floors(names, shared, crowd)
  const at = (step: Pad['step']) => {
    const floor = all.find((f) => f.pads.some((p) => p.step === step)) ?? all[0]!
    return { floor, pad: floor.pads.find((p) => p.step === step) ?? floor.pads[0]! }
  }
  if (whole) {
    const { floor, pad } = at(whole)
    return { floors: all, cubes: [], box: { floor: floor.key, pad: pad.step, x: pad.x, y: 0, z: floor.z }, rest: null }
  }

  const taken = new Map<Pad['step'], Set<number>>()
  /** Дорожки прямо перед ждущим человека: кубик там закрыл бы его. */
  const shadow = new Map<Pad['step'], Set<number>>()
  const yours = (row: Row) => toneOf(row) === 'you'
  const slots = new Map<Row, number>()
  // Ждущие человека выбирают место первыми.
  for (const row of [...shown].sort((a, b) => Number(yours(b)) - Number(yours(a)))) {
    const step = padOf(row)
    const used = taken.get(step) ?? new Set<number>()
    const dark = shadow.get(step) ?? new Set<number>()
    taken.set(step, used)
    shadow.set(step, dark)
    const room = Math.ceil(shown.filter((r) => padOf(r) === step).length / LANES) * LANES
    // Свой ряд у задачи один на всех шагах; занят — первое свободное место.
    const own = calm(step) ? 0 : ORDER[rows.indexOf(row) % LANES]!
    const free = [own, ...Array.from({ length: room }, (_, i) => i)].filter((s) => !used.has(s))
    const slot = free.find((s) => !dark.has(s)) ?? free[0]!
    used.add(slot)
    slots.set(row, slot)
    if (yours(row) && slot % LANES < LANES - 1) for (let col = 0; col < room / LANES; col++) dark.add(col * LANES + (slot % LANES) + 1)
  }
  const cubes = shown.map((row): Cube => {
    const step = padOf(row)
    const { floor, pad } = at(step)
    const slot = slots.get(row)!
    const col = Math.floor(slot / LANES)
    const cols = columns(step)
    const x = calm(step) ? pad.x + ((Math.max(cols, 2) - 1) / 2 - col) * (cols > 2 ? PITCH.calm : 38) : pad.x + ((cols - 1) / 2 - col) * PITCH.busy
    const tone = toneOf(row)
    const sat = step === 'wait' && spread ? seat(waiting.indexOf(row)) : undefined
    const spot = { floor: floor.key, pad: step, x: sat ? seatX(pad, sat.col) : x, y: laneY(sat ? sat.lane : slot % LANES), z: floor.z }
    // Ждущий человека перед шагом стоит у его края: на клетку без него нельзя.
    if (tone === 'you' && row.step && row.step < 4 && row.stops.includes(step as Name)) {
      const before = all[all.indexOf(floor) - 1]
      if (floor.pads[0] === pad && before) Object.assign(spot, { floor: before.key, x: before.x + before.w - 15, z: before.z })
      else spot.x = pad.x - pad.w / 2
    }
    return { id: row.id, number: row.number, title: row.title, tone, scale: calm(step) ? (cols > 2 && !sat ? 0.75 : 0.84) : 1, up: tone === 'you' ? LIFT : 0, label: row.mark === 'works' || row.mark === 'yours', ...spot }
  })
  const { floor, pad } = at('wait')
  const last = seat(places - 1)
  const rest = folded.size ? { floor: floor.key, pad: pad.step, x: seatX(pad, last.col), y: laneY(last.lane), z: floor.z, count: folded.size } : null
  return { floors: all, cubes, box: null, rest }
}

/** То, что лежит на нижних этажах: не задача очереди, а уже сделанное. */
export interface Stored extends Spot {
  id: string
  size: [number, number, number]
  tone: 'far' | 'live'
  number?: string
  icon?: 'epic'
}

/** Эпики и баги, что ждут выпуска, — на основной ветке, нынешняя версия — у покупателей. */
export function stored(all: Floor[], waiting: View['unreleased'], version: View['version']): Stored[] {
  const on = (key: FloorKey, y: number) => {
    const floor = all.find((f) => f.key === key)
    return floor && { floor: key, pad: floor.pads[0]!.step, x: floor.pads[0]!.x, y, z: floor.z }
  }
  const out: Stored[] = []
  const epics = waiting.filter((w) => w.epic !== null).length
  // Коробка — один эпик; остальные эпики и баги — числом.
  const more = Math.max(0, epics - 1) + waiting.reduce((sum, w) => sum + w.bugs, 0)
  const [box, few, live] = [on('base', -62), on('base', 62), on('live', 0)]
  if (box && epics) out.push({ ...box, id: 'waits:epic', size: [44, 44, 33], tone: 'far', icon: 'epic' })
  if (few && more) out.push({ ...few, id: 'waits:more', size: [32, 32, 32], tone: 'far', number: `+${more}` })
  if (live && version) out.push({ ...live, id: 'version', size: [74, 74, 46], tone: 'live', number: version.current })
  return out
}

export interface Camera {
  k: number
  ox: number
  oy: number
  oz: number
  cx: number
  cy: number
  ca: number
  sa: number
  cb: number
  sb: number
}

export const PITCH_ANGLE = 57
export const YAW = 25

/** Вся схема целиком: слева место под названия веток, сверху под подписи кубиков. */
export function camera(all: Floor[], width: number, height: number, yaw: number): Camera {
  const a = (PITCH_ANGLE * Math.PI) / 180
  const b = (yaw * Math.PI) / 180
  const left = Math.min(...all.map((f) => f.x))
  const right = Math.max(...all.map((f) => f.x + f.w))
  const at: Camera = { k: 1, ox: (left + right) / 2, oy: 0, oz: Math.max(...all.map((f) => f.z)) / 2, cx: 0, cy: 0, ca: Math.cos(a), sa: Math.sin(a), cb: Math.cos(b), sb: Math.sin(b) }
  const corners = all.flatMap((f) => [f.x, f.x + f.w].flatMap((x) => [-f.d / 2, f.d / 2].map((y) => project(at, x, y, f.z))))
  const xs = corners.map((p) => p[0])
  const ys = corners.map((p) => p[1])
  const low = height < 380
  const pad = { l: width < 560 ? 104 : 128, r: 26, t: low ? 52 : 66, b: low ? 20 : 30 }
  const [l, r, t, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]
  const k = Math.max(0.12, Math.min(1.7, (width - pad.l - pad.r) / (r - l), (height - pad.t - pad.b) / (bottom - t)))
  return { ...at, k, cx: (width + pad.l - pad.r) / 2 - (k * (l + r)) / 2, cy: (height + pad.t - pad.b) / 2 - (k * (t + bottom)) / 2 }
}

/** Сдвиг на экране от сдвига в мире. */
const along = (c: Camera, x: number, y: number, z: number): [number, number] => [c.k * (x * c.cb - y * c.sb), c.k * ((x * c.sb + y * c.cb) * c.ca - z * c.sa)]

export function project(c: Camera, x: number, y: number, z: number): [number, number] {
  const [dx, dy] = along(c, x - c.ox, y - c.oy, z - c.oz)
  return [c.cx + dx, c.cy + dy]
}

const matrix = (u: [number, number], v: [number, number], o: [number, number]) => `matrix(${[...u, ...v, ...o].map((n) => +n.toFixed(4)).join(',')})`

/** Горизонтальная плоскость: точка элемента (0, 0) — в `(x, y, z)` мира. */
export const plane = (c: Camera, x: number, y: number, z: number) => matrix(along(c, 1, 0, 0), along(c, 0, 1, 0), project(c, x, y, z))

/** Три видимые грани бруска `w × d × h` и его след на полу — от середины следа. */
export function faces(c: Camera, w: number, d: number, h: number) {
  const [right, near, down] = [along(c, 1, 0, 0), along(c, 0, 1, 0), along(c, 0, 0, -1)]
  return {
    top: matrix(right, near, along(c, -w / 2, -d / 2, h)),
    front: matrix(right, down, along(c, -w / 2, d / 2, h)),
    side: matrix(along(c, 0, -1, 0), down, along(c, w / 2, d / 2, h)),
    floor: matrix(right, near, along(c, -w / 2, -d / 2, 0)),
  }
}

/** Кто ближе к зрителю, тот рисуется поверх. */
export const depth = (c: Camera, x: number, y: number, z: number) => Math.round(((x - c.ox) * c.sb + (y - c.oy) * c.cb) * c.sa + z * c.ca) + 2000

const padAt = (all: Floor[], step: Pad['step']) => {
  const floor = all.find((f) => f.pads.some((p) => p.step === step))
  return floor && { floor, pad: floor.pads.find((p) => p.step === step)!, i: all.indexOf(floor) }
}

/** Где стоят заборы остановок. */
export function stopsAt(all: Floor[], stops: Name[]): (Spot & { pad: Name })[] {
  return stops.flatMap((step) => {
    const at = padAt(all, step)
    if (!at) return []
    const { floor, pad, i } = at
    const before = all[i - 1]
    const spot = floor.pads[0] === pad && before ? { floor: before.key, x: before.x + before.w - 4, z: before.z } : { floor: floor.key, x: pad.x - pad.w / 2, z: floor.z }
    return [{ ...spot, pad: step, y: 0 }]
  })
}

/** Пунктир от кубика по клеткам впереди; на другой этаж — дугой. Для `svg` поверх схемы. */
export function route(c: Camera, all: Floor[], from: Cube) {
  const order = all.flatMap((floor) => floor.pads.map((pad) => ({ floor, pad })))
  const start = order.findIndex((o) => o.pad.step === from.pad)
  if (start < 0 || from.tone === 'done') return ''
  const dot = (x: number, y: number, z: number) => project(c, x, y, z).map((n) => +n.toFixed(1)).join(' ')
  let last = { floor: order[start]!.floor, x: from.x, y: from.y }
  let d = `M${dot(last.x, last.y, last.floor.z)}`
  for (const { floor, pad } of order.slice(start + 1)) {
    const next = { floor, x: pad.x, y: from.y * 0.5 }
    if (floor === last.floor) d += `L${dot(next.x, next.y, floor.z)}`
    else d += `Q${dot((last.x + next.x) / 2, (last.y + next.y) / 2, last.floor.z + 30)} ${dot(next.x, next.y, floor.z)}`
    last = next
  }
  return d
}

export interface Rect {
  l: number
  t: number
  r: number
  b: number
}

export const meets = (a: Rect, b: Rect) => a.l < b.r && a.r > b.l && a.t < b.b && a.b > b.t

/** Что подписи не занимать: `hard` — никогда, остальное — по возможности. `owner` — свой кубик. */
export interface Wall {
  rect: Rect
  owner?: string
  hard?: boolean
}

export interface Tag {
  id: string
  /** Верх кубика, откуда идёт ножка. */
  x: number
  y: number
  w: number
  h: number
  /** Ждёт человека: ставится первой. */
  first: boolean
}

const overlaps = (rect: Rect, walls: Wall[], id: string) => walls.filter((w) => w.owner !== id && meets(rect, w.rect))

/** Подъём над кубиком и сдвиг вбок для каждой подписи; `null` — свободного места нет. */
export function placeLabels(tags: Tag[], walls: Wall[], size: { width: number; height: number }) {
  const got = new Map<string, { up: number; dx: number } | null>()
  const done: Rect[] = []
  const stems: Rect[] = []
  const stem = (tag: Tag, up: number): Rect => ({ l: tag.x - 1, r: tag.x + 1, t: tag.y - up, b: tag.y })
  /** Над кубиком того, кто ждёт человека, место его подписи. */
  const reserved = tags.filter((t) => t.first).map((t) => stem(t, 60))
  // Ждущие человека — последними: их подпись встаёт выше уже расставленных.
  for (const tag of [...tags].sort((a, b) => Number(a.first) - Number(b.first) || b.y - a.y)) {
    const ceiling = tag.first ? Math.min(Infinity, ...done.map((d) => d.t)) : Infinity
    const side = Math.max(0, Math.floor(tag.w / 2 - 11))
    const shifts = [0, side, -side]
    for (let d = 12; d < side; d += 12) shifts.push(d, -d)
    let best: { up: number; dx: number; rect: Rect; cost: number } | null = null
    for (let up = 13; up <= 163; up += 5)
      for (const dx of shifts) {
        const rect = { l: tag.x + dx - tag.w / 2 - 2, r: tag.x + dx + tag.w / 2 + 2, t: tag.y - up - tag.h - 2, b: tag.y - up + 2 }
        if (rect.t < 0 || rect.l < 0 || rect.r > size.width || done.some((d) => meets(rect, d))) continue
        const under = overlaps(rect, walls, tag.id)
        if (under.some((w) => w.hard)) continue
        // Ножка через чужую подпись путает, чья она: лучше отойти вбок.
        const crossed = done.filter((d) => meets(stem(tag, up), d)).length + stems.filter((s) => meets(rect, s)).length
        const below = rect.t > ceiling - 10 ? 500 : 0
        const taking = tag.first ? 0 : reserved.filter((s) => meets(rect, s)).length
        const cost = up + Math.abs(dx) * 0.3 + under.length * 90 + (crossed + taking) * 100 + below
        if (!best || cost < best.cost) best = { up, dx, rect, cost }
      }
    if (best) done.push(best.rect), stems.push(stem(tag, best.up))
    got.set(tag.id, best && { up: best.up, dx: best.dx })
  }
  return got
}

/** Какие из надписей на полу оставить: каждая следующая не должна налезать на оставленные. */
export function keep(signs: { id: string; rect: Rect }[]) {
  const kept: Rect[] = []
  return new Set(
    signs.flatMap(({ id, rect }) => {
      if (kept.some((k) => meets(k, rect))) return []
      kept.push(rect)
      return [id]
    }),
  )
}
