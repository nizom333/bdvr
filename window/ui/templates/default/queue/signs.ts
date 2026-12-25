/** Что на схеме написано: названия этажей, знаки клеток и подписи кубиков. */
import { computed } from 'vue'
import type { View } from '../../../core'
import { CUBE, type FloorKey, type place, type Stored } from '../../../scheme'
import type { Words } from '../../../words'
import { branch, stepName, type walk } from '../walk'
import type { Label, Point, Sign } from './marks'

interface Shown {
  view: View
  words: Words
  selected: string
  floor?: FloorKey
  names: string[]
  scene: ReturnType<typeof place>
  stock: Stored[]
  at: ReturnType<typeof walk>
  here?: string
}

/** Что лежит на ветке словами: у основной — что ждёт выпуска, у покупателей — их версия. */
function floorNote({ view, words, names }: Pick<Shown, 'view' | 'words' | 'names'>, key: FloorKey) {
  const { captions } = words.scheme
  if (key === 'live' && view.version) return `v${view.version.current}, ${captions.live}`
  if (key !== 'base' || !names.includes('live')) return captions[key]
  const epics = view.unreleased.filter((w) => w.epic !== null).length
  const bugs = view.unreleased.reduce((sum, w) => sum + w.bugs, 0)
  const waiting = [epics && words.scheme.epics(epics), bugs && words.bugs(bugs)].filter(Boolean)
  return waiting.length ? `${words.scheme.waiting}: ${waiting.join(', ')}` : captions.ready
}

export function floorTitle({ view, words, selected, names }: Pick<Shown, 'view' | 'words' | 'selected' | 'names'>, key: FloorKey) {
  const named = branch(words, view, key)
  const own = key === 'task' && view.queue.find((r) => r.id === selected)?.id
  const code = !!own || key === 'base' || key === 'live' || (key === 'release' && !!view.version?.next)
  return { icon: named.icon, text: own || (named.label ?? ''), note: floorNote({ view, words, names }, key), code }
}

/** На нижних этажах — только название ветки и что на ней. */
const UNSIGNED = ['base', 'release', 'live']

export function useSigns(shown: () => Shown) {
  const signs = computed(() => {
    const all = shown()
    const { view, words, scene, here, at, floor } = all
    const done = view.queue.filter((r) => r.step === 4).length
    const waits = view.queue.filter((r) => r.step === null && r.mark !== 'done').length
    return scene.floors.flatMap((f): Sign[] => {
      const front = f.d / 2
      return [
        { id: `floor:${f.key}`, kind: 'name', at: [f.x, front, f.z] as Point, floor: f.key, rank: 0, selected: floor === f.key, ...floorTitle(all, f.key) },
        ...f.pads.filter((p) => !UNSIGNED.includes(p.step)).map((p): Sign => {
          const now = p.step === here
          let text = p.step === 'wait' ? `${words.scheme.waits} ${waits}` : stepName(words, view, p.step)
          if (p.step === 'merge' && done) text = `${text} ${words.scheme.merged(done, view.queue.length)}`
          return {
            id: `step:${p.step}`,
            kind: 'step',
            at: [p.x, front, f.z],
            text,
            tone: now ? `here ${at!.tone}` : '',
            floor: f.key,
            rank: now ? 1 : p.step === 'wait' ? 2 : p.step === 'merge' ? 3 : 4,
          }
        }),
      ]
    })
  })

  const labels = computed(() => {
    const { view, scene, selected } = shown()
    const out: Label[] = scene.cubes
      .filter((c) => c.label || c.id === selected)
      .map((c) => ({
        id: c.id,
        at: [c.x, c.y, c.z + c.up + CUBE * c.scale],
        number: c.number,
        text: c.title,
        icon: c.tone !== 'you' ? undefined : view.queue.find((r) => r.id === c.id)?.asks ? 'ask' : 'stop',
        tone: c.tone === 'you' ? 'you' : c.id === selected ? 'me' : '',
      }))
    if (scene.box) out.push({ id: 'box', at: [scene.box.x, 0, scene.box.z + 46], text: view.progress?.title ?? '', icon: 'epic', tone: '' })
    return out
  })

  /** Кубики, которые подписи стараются не закрывать. */
  const solid = computed(() => [
    ...shown().scene.cubes.map((c) => ({ id: c.id, at: [c.x, c.y, c.z + c.up + (CUBE * c.scale) / 2] as Point, you: c.tone === 'you', side: CUBE * c.scale * 1.2 })),
    ...shown().stock.map((s) => ({ id: s.id, at: [s.x, s.y, s.z + s.size[2] / 2] as Point, you: false, side: s.size[0] * 1.2 })),
  ])

  return { signs, labels, solid }
}
