/** Какую задачу показывает путь и на каком она шаге: одно для пути и строки под ним. */
import type { Step, View } from '../../core'
import type { Words } from '../../words'
import type { FloorKey } from '../../scheme'
import type { IconName } from './Icon.vue'

const ICONS: Record<Step['name'], IconName> = {
  code: 'code',
  check: 'test',
  accept: 'accept',
  merge: 'merge',
  review: 'review',
  run: 'shield',
  base: 'branch',
  release: 'release',
  live: 'store',
}

export const icon = (name: Step['name']) => ICONS[name]

const FLOOR_ICONS = { task: 'branch', epic: 'epic', base: 'branch', release: 'release', live: 'store' } as const satisfies Record<FloorKey, IconName>

/** Ветка пути или этажа схемы: значок и как она называется. */
export function branch(words: Words, { road, version }: Pick<View, 'road' | 'version'>, key: FloorKey) {
  // Ветки выпуска у bdvr нет: этаж называется по номеру, что соберётся следующим.
  const next = version?.next?.replace(/\.0$/, '')
  const release = next ? `${words.branches.release}/${next}` : words.branches.release
  const names = { task: words.branches.task, epic: road.epic ? words.branches.epic : words.branches.shared, base: road.base, release, live: road.live }
  return { key, icon: FLOOR_ICONS[key], label: names[key] }
}

/** Выбранная задача очереди, а выбрана не из очереди — та, что идёт. `at` — первый непройденный шаг. */
export function walk(view: View, selected: string) {
  const queue = view.queue
  const row = queue.find((r) => r.id === selected) ?? queue.find((r) => r.mark === 'yours' || r.mark === 'works') ?? queue[0]
  if (!row?.steps.length) return null
  const open = row.steps.findIndex((s) => s.state !== 'done')
  const at = open < 0 ? row.steps.length - 1 : open
  const state = row.steps[at]!.state
  const tone = state === 'you' ? 'you' : state === 'now' ? (row.program || at > 0 ? 'program' : 'agent') : state === 'done' ? 'done' : 'idle'
  return { row, steps: row.steps, at, tone } as const
}

/** Шаги после слияния задачи, общие для всей очереди; чего она не сделает, того здесь нет. */
export const wholeSteps = (view: View) => view.queue[0]?.steps.slice(4) ?? []

export function stepName(words: Words, view: View, name: Step['name'], short = false) {
  if (name === 'base' && !view.road.live) return words.landed
  return (short ? words.shortSteps : words.pathSteps)[name]
}
