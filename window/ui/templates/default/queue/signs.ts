/** Что на схеме написано: названия этажей, знаки клеток и подписи кубиков. */
import { computed } from 'vue'
import type { View } from '../../../core'
import { CUBE, type FloorKey, type place } from '../../../scheme'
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
  at: ReturnType<typeof walk>
  here?: string
}

export function floorTitle({ view, words, selected, names }: Pick<Shown, 'view' | 'words' | 'selected' | 'names'>, key: FloorKey) {
  const named = branch(words, view.road, key)
  const own = key === 'task' && view.queue.find((r) => r.id === selected)?.id
  const note = key === 'base' && names.includes('live') ? words.scheme.captions.ready : words.scheme.captions[key]
  return { icon: named.icon, text: own || (named.label ?? ''), note, code: !!own || key === 'base' || key === 'live' }
}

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
        ...f.pads.map((p): Sign => {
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
  const solid = computed(() => shown().scene.cubes.map((c) => ({ id: c.id, at: [c.x, c.y, c.z + c.up + (CUBE * c.scale) / 2] as Point, you: c.tone === 'you', side: CUBE * c.scale * 1.2 })))

  return { signs, labels, solid }
}
