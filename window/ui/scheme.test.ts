import { expect, test } from 'vitest'
import { screens } from './demo/shop'
import { type Camera, camera, type Cube, CUBE, depth, floors, meets, place, placeLabels, project, route, stopsAt, stored, type Rect } from './scheme'

const view = screens.Main!.view
const names = view.queue[0]!.steps.map((s) => s.name)
const rows = view.queue
const scene = (queue = rows) => place(names, queue, true)
const cube = (number: string, queue = rows) => scene(queue).cubes.find((c) => c.number === number)!

test('этажи — по веткам проекта, верхний — ветка задачи, нижний — то, что у покупателей', () => {
  const all = floors(names, true)
  expect(all.map((f) => [f.key, f.steps])).toEqual([
    ['task', ['code', 'check', 'accept']],
    ['epic', ['merge', 'review', 'run']],
    ['base', ['base']],
    ['release', ['release']],
    ['live', ['live']],
  ])
  const four = names.slice(0, 4)
  expect(floors(four, false).map((f) => f.key)).toEqual(['task', 'base'])
  // Группа, которую целиком не вливают: прогона нет, а общая ветка есть.
  expect(floors(four, true).map((f) => f.key)).toEqual(['task', 'epic'])
})

test('кубики стоят на клетке своего шага: идущий и ждущий человека — с подписью, остальные номером', () => {
  expect(cube('3')).toMatchObject({ floor: 'task', pad: 'code', tone: 'you', label: true })
  expect(cube('4')).toMatchObject({ floor: 'task', pad: 'code', tone: 'agent', label: true })
  expect(cube('5')).toMatchObject({ floor: 'task', pad: 'check', tone: 'program', label: true })
  expect(cube('1')).toMatchObject({ floor: 'epic', pad: 'merge', tone: 'done', label: false })
  expect(cube('6')).toMatchObject({ floor: 'task', pad: 'wait', tone: 'wait', label: false })
})

test('двое на одном шаге не стоят друг в друге', () => {
  const [a, b] = [cube('3'), cube('4')]
  expect(a.y).not.toBe(b.y)
})

test('шестьдесят задач стоят каждая на своём месте', () => {
  const many = Array.from({ length: 60 }, (_, i) => ({ ...rows[i % rows.length]!, id: `x.${i}`, number: `${i}` }))
  const { cubes, rest } = place(names, many, true)
  // Часть ждущих сложена в «+N».
  expect(cubes.length + rest!.count).toBe(60)
  expect(new Set([...cubes, rest!].map((c) => `${c.floor} ${c.x} ${c.y}`)).size).toBe(cubes.length + 1)
})

test('из двенадцати ждущих видны первые четыре, остальные — числом; пять помещаются все', () => {
  const waiting = (count: number) => Array.from({ length: count }, (_, i) => ({ ...rows[5]!, id: `x.${i + 1}`, number: `${i + 1}` }))
  const crowd = place(names, waiting(12), true)
  expect(crowd.cubes.map((c) => c.number)).toEqual(['1', '2', '3', '4'])
  expect(crowd.rest).toMatchObject({ floor: 'task', pad: 'wait', count: 8 })
  expect(crowd.cubes.map((c) => `${c.x} ${c.y}`)).not.toContain(`${crowd.rest!.x} ${crowd.rest!.y}`)

  // Ни один кубик не стоит прямо перед другим: его номер был бы закрыт.
  const spots = [...crowd.cubes, crowd.rest!]
  for (const a of spots) for (const b of spots) if (a !== b && a.x === b.x) expect(Math.abs(a.y - b.y)).toBeGreaterThanOrEqual(2 * CUBE)

  const five = place(names, waiting(5), true)
  expect(five.cubes).toHaveLength(5)
  expect(five.rest).toBeNull()
  expect(place(names, waiting(6), true).rest!.count).toBe(2)
  expect(place(names, [], true).rest).toBeNull()
})

test('пока идёт прогон эпика, задачи сложены в коробку на этаже этого шага', () => {
  const run = rows.map((r) => ({ ...r, step: 4, mark: 'done' as const, steps: r.steps.map((s) => ({ ...s, state: (s.name === 'run' ? 'now' : 'done') as 'now' | 'done' | 'ahead' })) }))
  run.forEach((r) => r.steps.slice(6).forEach((s) => (s.state = 'ahead')))
  const got = place(names, run, true)
  expect(got.cubes).toEqual([])
  expect(got.box).toMatchObject({ floor: 'epic', pad: 'run' })
})

test('камера помещает все этажи в окно, поворот их не теряет', () => {
  const { floors: all } = scene()
  for (const [width, yaw] of [[812, 25], [380, 8], [1100, 59]] as const) {
    const view = camera(all, width, 480, yaw)
    for (const f of all)
      for (const x of [f.x, f.x + f.w])
        for (const y of [-f.d / 2, f.d / 2]) {
          const [sx, sy] = project(view, x, y, f.z)
          expect(sx).toBeGreaterThanOrEqual(0)
          expect(sx).toBeLessThanOrEqual(width)
          expect(sy).toBeGreaterThanOrEqual(0)
          expect(sy).toBeLessThanOrEqual(480)
        }
  }
})

const box = (l: number, t: number, w: number, h: number): Rect => ({ l, t, r: l + w, b: t + h })

test('подписи соседних кубиков не налезают и не закрывают кубик, который ждёт человека', () => {
  const waiting = box(182, 182, 36, 36)
  const labels = [
    { id: 'other', x: 200, y: 215, w: 140, h: 23, first: false },
    { id: 'you', x: 200, y: 182, w: 140, h: 23, first: true },
    { id: 'near', x: 215, y: 190, w: 140, h: 23, first: false },
  ]
  const got = placeLabels(labels, [{ rect: waiting, owner: 'you', hard: true }], { width: 500, height: 400 })
  const rects = labels.flatMap((l) => {
    const at = got.get(l.id)
    return at ? [box(l.x + at.dx - l.w / 2, l.y - at.up - l.h, l.w, l.h)] : []
  })
  expect(got.get('you')).toBeTruthy()
  for (const [i, a] of rects.entries()) for (const b of rects.slice(i + 1)) expect(meets(a, b)).toBe(false)
  for (const [i, l] of labels.entries()) if (l.id !== 'you' && got.get(l.id)) expect(meets(rects[i]!, waiting)).toBe(false)
})

test('остановка стоит там, где работа упрётся: у края прежнего этажа или перед клеткой шага', () => {
  const { floors: all } = scene()
  const [task, epic] = [all[0]!, all[1]!]
  expect(stopsAt(all, ['merge']).map((g) => [g.floor, g.x])).toEqual([['task', task.x + task.w - 4]])
  expect(stopsAt(all, ['run']).map((g) => [g.floor, g.x])).toEqual([['epic', epic.pads[2]!.x - epic.pads[2]!.w / 2]])
  expect(epic.pads[2]!.step).toBe('run')
  expect(stopsAt(all, ['code'])).toHaveLength(1)
})

test('путь выбранной задачи идёт по всем клеткам впереди и перепрыгивает на этажи дугой', () => {
  const { floors: all, cubes } = scene()
  const view = camera(all, 812, 482, 25)
  const d = route(view, all, cubes.find((c) => c.number === '3')!)
  expect(d.match(/L/g)).toHaveLength(4)
  expect(d.match(/Q/g)).toHaveLength(4)
  expect(route(view, all, cubes.find((c) => c.number === '6')!).match(/[LQ]/g)).toHaveLength(9)
})

test('ждущий человека кубик подписью не закрыть, даже если другого места ей нет', () => {
  const tag = { id: 'other', x: 100, y: 200, w: 80, h: 23, first: false }
  const above = box(0, 0, 200, 190)
  expect(placeLabels([tag], [{ rect: above, hard: true }], { width: 200, height: 200 }).get('other')).toBeNull()
  expect(placeLabels([tag], [{ rect: above }], { width: 200, height: 200 }).get('other')).toBeTruthy()
})

test('остановленный перед слиянием стоит у края ветки задачи, а не на клетке слияния', () => {
  const stopped = rows.map((r) => (r.number === '3' ? { ...r, step: 3, stops: ['merge' as const] } : r))
  const [task] = scene(stopped).floors
  expect(cube('3', stopped)).toMatchObject({ floor: 'task', x: task!.x + task!.w - 15, up: 20 })
})

/** Контур кубика на экране — выпуклая оболочка восьми углов. */
function outline(eye: Camera, c: Cube): [number, number][] {
  const side = CUBE * c.scale
  const points = [-side / 2, side / 2].flatMap((dx) => [-side / 2, side / 2].flatMap((dy) => [0, side].map((dz) => project(eye, c.x + dx, c.y + dy, c.z + c.up + dz))))
  points.sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const turn = (o: number[], a: number[], b: number[]) => (a[0]! - o[0]!) * (b[1]! - o[1]!) - (a[1]! - o[1]!) * (b[0]! - o[0]!)
  const half = (list: [number, number][]) => list.reduce<[number, number][]>((out, p) => {
    while (out.length > 1 && turn(out.at(-2)!, out.at(-1)!, p) <= 0) out.pop()
    return [...out, p]
  }, []).slice(0, -1)
  return [...half(points), ...half([...points].reverse())]
}
/** Пересекаются ли выпуклые контуры: нет разделяющей оси — значит да. Касание до точки не в счёт. */
function covers(a: [number, number][], b: [number, number][]) {
  return [a, b].every((shape) => shape.every((p, i) => {
    const q = shape[(i + 1) % shape.length]!
    const along = (s: [number, number][]) => s.map((v) => (v[0] * (q[1] - p[1]) - v[1] * (q[0] - p[0])) / Math.hypot(q[0] - p[0], q[1] - p[1]))
    const [x, y] = [along(a), along(b)]
    return Math.min(Math.max(...x), Math.max(...y)) - Math.max(Math.min(...x), Math.min(...y)) > 1
  }))
}
function hidden(queue: typeof rows) {
  const { floors: all, cubes } = scene(queue)
  const eye = camera(all, 812, 482, 25)
  const near = (c: Cube) => depth(eye, c.x, c.y, c.z)
  return cubes.filter((c) => c.tone === 'you').flatMap((you) => cubes.filter((c) => c !== you && near(c) >= near(you) && covers(outline(eye, you), outline(eye, c))).map((c) => `${you.number} под ${c.number}`))
}

test('ждущий человека кубик не закрыт ни одним соседним, кто бы ни ждал', () => {
  expect(hidden(rows)).toEqual([])
  for (const [i, one] of rows.entries()) {
    if (one.step === null || one.mark === 'done') continue
    const queue = rows.map((r, j) => ({ ...r, mark: j === i ? ('yours' as const) : r.mark === 'yours' ? ('works' as const) : r.mark }))
    expect(hidden(queue)).toEqual([])
  }
  // Пятеро на одном шаге: второй столбец тоже не наезжает.
  expect(hidden(rows.map((r) => (r.step === 4 || r.step === null ? r : { ...r, step: 0 })).concat([0, 1, 2].map((n) => ({ ...rows[3]!, id: `more.${n}`, number: `${10 + n}` }))))).toEqual([])
})

test('на этаже основной ветки лежат эпик и число багов, на последнем — коробка с нынешней версией', () => {
  const { floors: all } = scene()
  const got = stored(all, view.unreleased, view.version)
  expect(got.map((s) => [s.floor, s.tone, s.icon ?? s.number])).toEqual([
    ['base', 'far', 'epic'],
    ['base', 'far', '+4'],
    ['live', 'live', '1.8.0'],
  ])
  const since = view.unreleased[0]!.since
  const two = [{ epic: 'А', bugs: 0, since }, { epic: 'Б', bugs: 0, since }, { epic: null, bugs: 4, since }]
  expect(stored(all, two, null).map((s) => s.icon ?? s.number)).toEqual(['epic', '+5'])
  expect(stored(all, [], null)).toEqual([])
  expect(stored(floors(names.slice(0, 4), false), view.unreleased, view.version).map((s) => s.floor)).toEqual(['base', 'base'])
})

test('подпись ждущего человека стоит выше соседних, даже когда его кубик расставляют первым', () => {
  const labels = [
    { id: 'near', x: 200, y: 250, w: 130, h: 23, first: false },
    { id: 'you', x: 200, y: 220, w: 135, h: 23, first: true },
    { id: 'far', x: 260, y: 260, w: 140, h: 23, first: false },
  ]
  const got = placeLabels(labels, [{ rect: box(180, 220, 40, 45), owner: 'you', hard: true }], { width: 500, height: 400 })
  const top = (id: string) => labels.find((l) => l.id === id)!.y - got.get(id)!.up - 23
  expect(top('you')).toBeLessThan(top('near'))
  expect(top('you')).toBeLessThan(top('far'))
})
