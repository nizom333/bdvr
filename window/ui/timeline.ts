/** Шкала времени: из прошлого и прогноза снимка — полосы мест и человека, и каким окно будет в тот момент прогноза. */
import { moment, type Forecast, type Need, type Row, type Segment, type Step, type View, type What } from './core'
import { clock } from './templates/default/queue/clock'
import type { Words } from './words'

export interface Bar {
  kind: Segment['kind'] | 'you' | 'mine'
  /** `null` — ждали без задачи или это этап эпика целиком. */
  task: string | null
  stage: 'review' | 'run' | 'merge' | null
  /** Зачем человек: у прошлого не сказано. */
  stop: Need['stop'] | null
  from: number
  to: number
  rough: boolean
}

export interface Timeline {
  lanes: Bar[][]
  you: Bar[]
  /** Края шкалы. */
  start: number
  finish: number
  /** Нужен ли человек в показанный момент и сколько раз ещё понадобится; своё дело не в счёт. */
  asks: boolean
  later: number
  /** Когда впервые понадобится. */
  first: number | null
  end: number | null
}

const MINUTE = 60_000
/** Как в макете: не уже трёх с половиной часов и не шире семи. */
const LEAST = 210 * MINUTE
const MOST = 420 * MINUTE

const halfHour = (at: number) => {
  const date = new Date(at)
  date.setMinutes(date.getMinutes() < 30 ? 0 : 30, 0, 0)
  return date.getTime()
}

const whose = (what: What) => ({ task: 'task' in what ? what.task : null, stage: 'stage' in what ? what.stage : null })

function place(past: Segment[], ahead: Forecast['places'][number], paused: Map<string, number>, now: number): Bar[] {
  const bars: Bar[] = past.map((s) => ({ kind: s.kind, task: s.task, stage: null, stop: null, from: Date.parse(s.from), to: s.to === null ? now : Date.parse(s.to), rough: false }))
  const open = past.flatMap((s, i) => (s.to === null ? [bars[i]!] : []))
  const next = ahead.map((a): Bar => ({ kind: a.kind, ...whose(a.what), stop: null, from: moment(a.from, now), to: moment(a.to, now), rough: a.rough }))
  // Ждущая лимита — та, что последней стояла на этом месте: штрих тянется до конца её паузы.
  const limit = open.find((bar) => bar.kind === 'limit')
  const last = bars.findLast((bar) => bar.task)?.task
  const until = last ? paused.get(last) : undefined
  if (limit && until) Object.assign(limit, { task: last, to: Math.max(Math.min(until, ...next.map((bar) => bar.from)), now) })
  for (const bar of next) {
    // Идущее сейчас и его прогноз — одна полоса.
    const same = open.find((o) => o.kind === bar.kind && o.task === bar.task && bar.from <= now + 1000)
    if (same) Object.assign(same, { to: bar.to, rough: bar.rough })
    else bars.push(bar)
  }
  return bars.filter((bar) => bar.to > bar.from)
}

function person(view: View, now: number): Bar[] {
  const bars: Bar[] = view.asked.map((a) => ({ kind: 'you', task: a.task, stage: null, stop: null, from: Date.parse(a.from), to: a.to === null ? now : Date.parse(a.to), rough: false }))
  const open = view.asked.flatMap((a, i) => (a.to === null ? [bars[i]!] : []))
  for (const need of view.forecast?.person ?? []) {
    const { task, stage } = whose(need.what)
    const bar: Bar = { kind: need.stop === 'own' ? 'mine' : 'you', task, stage, stop: need.stop, from: moment(need.from, now), to: moment(need.to, now), rough: false }
    const same = open.find((o) => o.task === task && bar.from <= now)
    if (same) Object.assign(same, { to: Math.max(bar.to, now), stop: need.stop, stage })
    else bars.push(bar)
  }
  return bars.sort((a, b) => a.from - b.from)
}

/** `at` — показанный момент: настоящий или тот, до которого пущено время. */
export function timeline(view: View, now: number, at = now): Timeline {
  const paused = new Map(view.queue.flatMap((r): [string, number][] => (r.paused && Date.parse(r.paused) > now ? [[r.id, Date.parse(r.paused)]] : [])))
  const count = Math.max(view.places.length, view.forecast?.places.length ?? 0)
  const lanes = Array.from({ length: count }, (_, i) => place(view.places[i] ?? [], view.forecast?.places[i] ?? [], paused, now))
  const you = person(view, now)
  const end = view.forecast?.end ? moment(view.forecast.end, now) : null

  const all = [...lanes.flat(), ...you]
  const first = Math.min(now, ...all.map((bar) => bar.from))
  const far = Math.max(end ?? now, ...all.map((bar) => bar.to))
  let start = halfHour(first)
  let finish = halfHour(Math.max(far + 12 * MINUTE, start + LEAST, now + 6 * MINUTE) + 30 * MINUTE - 1)
  if (finish - start > MOST) {
    start = Math.max(start, halfHour(now - 90 * MINUTE))
    finish = Math.min(finish, start + MOST)
  }
  const seen = (bar: Bar) => bar.to > start && bar.from < finish

  const calls = you.filter((bar) => bar.kind === 'you')
  const later = calls.filter((bar) => bar.from > at)
  return {
    lanes: lanes.map((lane) => lane.filter(seen)),
    you: you.filter(seen),
    start,
    finish,
    asks: calls.some((bar) => bar.from <= at && bar.to >= at),
    later: later.length,
    first: later[0]?.from ?? null,
    end,
  }
}

/** Заголовок шкалы и строка под ним: сколько раз человек ещё нужен и когда эпик будет влит. */
export function heading(view: View, model: Timeline, at: number | null, words: Words) {
  const t = words.timeline
  const { asks, later, first, end } = model
  const [done, , , , left] = view.progress?.parts ?? [0, 0, 0, 0, 1]
  const finished = done > 0 && !left && !view.now.length && end === null
  const title = asks
    ? view.forecast ? t.needed(later) : t.neededNow
    : later ? t.later(later, clock(first!, words)) : finished ? t.finished : t.free
  let note
  if (at !== null) note = t.back
  else if (!view.forecast) note = view.running || finished ? '' : t.stopped
  else if (end === null) note = view.paused ? t.paused : t.noDate
  else note = t.into(view.road.base, clock(end, words))
  return { title, note }
}

/** Слова строк для задач, какими они будут. */
export type Says = Record<'code' | 'check' | 'yours' | 'ready' | 'done', string>

const iso = (at: number) => new Date(at).toISOString()
const fixed = (at: number) => ({ at: iso(at), after: 0 })

function stateAt(row: Row, view: View, now: number, at: number, says: Says): Row {
  const mine = <T extends { what: What }>(all: T[]) => all.filter((x) => 'task' in x.what && x.what.task === row.id)
  const spans = <T extends Forecast['person'][number] | Forecast['places'][number][number]>(all: T[]) =>
    all.map((x) => ({ ...x, from: moment(x.from, now), to: moment(x.to, now) })).filter((x) => x.to > x.from)
  const work = spans(mine(view.forecast!.places.flat()))
  const needs = spans(mine(view.forecast!.person))
  if (!work.length && !needs.length) return row

  const covers = (x: { from: number; to: number }) => x.from <= at && at < x.to
  const need = needs.find(covers)
  const going = work.find(covers)
  const over = [...work, ...needs].every((x) => x.to <= at) && (work.length > 0 || needs.some((n) => n.stop === 'own'))
  let next: Pick<Row, 'mark' | 'words' | 'step' | 'program'>
  if (need && need.stop !== 'own') next = { mark: 'yours', words: says.yours, step: row.step ?? 0, program: false }
  else if (need) next = { mark: 'own', words: row.words, step: row.step, program: false }
  else if (going) {
    const program = going.kind === 'program'
    next = { mark: 'works', words: program ? says.check : says.code, step: program ? 1 : 0, program }
  } else if (over) next = { mark: 'done', words: says.done, step: 4, program: false }
  else if (row.mark === 'yours' || row.mark === 'works') next = { mark: 'ready', words: says.ready, step: row.step, program: false }
  else return row

  const steps = row.steps.map((step, i): Step => {
    if (i > 3 || next.step === null) return step
    if (i < next.step) return { ...step, state: 'done' }
    if (i > next.step) return { ...step, state: 'ahead' }
    const state = next.mark === 'yours' ? 'you' : next.mark === 'works' ? 'now' : 'ahead'
    if (!going) return { ...step, state }
    const spent = row.step === i ? step.time.secs + (step.time.since ? (now - Date.parse(step.time.since)) / 1000 : 0) : 0
    return { ...step, state, time: { secs: spent + (at - Math.max(going.from, now)) / 1000, since: null } }
  })
  const paused = row.paused && Date.parse(row.paused) > at ? row.paused : null
  return { ...row, ...next, steps, paused, asks: next.mark === 'yours', retry: null }
}

/** Этап эпика целиком в тот момент: ревью, прогон и слияние одни на всю очередь. */
function stageAt(step: Step, view: View, now: number, at: number): Step {
  const stage = step.name === 'base' ? 'merge' : step.name
  const is = (what: What) => 'stage' in what && what.stage === stage
  const work = view.forecast!.places.flat().filter((a) => is(a.what))
  const need = view.forecast!.person.find((n) => is(n.what))
  const all = [...work, ...(need ? [need] : [])].map((x) => ({ from: moment(x.from, now), to: moment(x.to, now) }))
  if (!all.length) return step
  if (need && moment(need.from, now) <= at && at < moment(need.to, now)) return { ...step, state: 'you' }
  if (all.some((x) => x.from <= at && at < x.to)) return { ...step, state: 'now' }
  return all.every((x) => x.to <= at) ? { ...step, state: 'done' } : step
}

/** Снимок, каким он станет к `at` по прогнозу. Моменты в нём уже переведены во время от `now`. */
export function foreseen(view: View, now: number, at: number, says: Says): View {
  const forecast = view.forecast
  if (!forecast) return view
  const queue = view.queue.map((row) => {
    const next = stateAt(row, view, now, at, says)
    return { ...next, steps: next.steps.map((s, i) => (i > 3 ? stageAt(s, view, now, at) : s)) }
  })
  const running = queue.flatMap((r) => {
    const time = r.mark === 'works' && r.step !== null ? r.steps[r.step]?.time : undefined
    return time ? [{ id: r.id, title: r.title, mark: 'works' as const, words: r.words, program: r.program, session: r.session, time }] : []
  })
  const asked = forecast.person
    .filter((n) => 'task' in n.what && moment(n.from, now) <= at && at < moment(n.to, now))
    .map((n) => ({ task: (n.what as { task: string }).task, from: iso(moment(n.from, now)), to: null }))
  const places = forecast.places.map((place) =>
    place
      .map((a) => ({ a, from: moment(a.from, now), to: moment(a.to, now) }))
      .filter(({ from, to }) => to > at && to > from)
      .map(({ a, from, to }) => ({ ...a, from: fixed(from), to: fixed(to) })),
  )
  const end = forecast.end && fixed(Math.max(moment(forecast.end, now), at))
  return { ...view, queue, now: running, asked, forecast: { ...forecast, places, end } }
}
