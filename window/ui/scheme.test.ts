import { expect, test } from 'vitest'
import { screens } from './demo/shop'
import { camera, floors, meets, place, placeLabels, project, route, stopsAt, type Rect } from './scheme'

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
  const { cubes } = place(names, many, true)
  expect(cubes).toHaveLength(60)
  expect(new Set(cubes.map((c) => `${c.floor} ${c.x} ${c.y}`)).size).toBe(60)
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
  expect(stopsAt(all, ['merge']).map((g) => [g.floor, g.x])).toEqual([['task', task.x + task.w - 15]])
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
