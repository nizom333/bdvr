/** Надписи на схеме: что они такое и как расставляются по нарисованному. */
import { type Camera, type FloorKey, keep, placeLabels, project, type Rect, type Tag, type Wall } from '../../../scheme'
import type { IconName } from '../Icon.vue'

export type Point = [x: number, y: number, z: number]
/** Надпись на полу: название этажа или знак клетки. */
export interface Sign {
  id: string
  kind: 'name' | 'step'
  at: Point
  icon?: IconName
  text: string
  note?: string
  /** Имя ветки git, а не название словами. */
  code?: boolean
  /** Цвет знака той клетки, где стоит выбранная задача. */
  tone?: string
  floor: FloorKey
  rank: number
  selected?: boolean
}
/** Подпись над кубиком. */
export interface Label {
  id: string
  at: Point
  number?: string
  text: string
  icon?: IconName
  tone: 'you' | 'me' | ''
}
export interface Solid {
  id: string
  at: Point
  you: boolean
  side: number
}

const rectOf = (x: number, y: number, w: number, h: number): Rect => ({ l: x, t: y, r: x + w, b: y + h })

/** Размеры надписей знает только нарисованная страница: расставляются после отрисовки. */
export function layout(el: HTMLElement, { camera, size, signs, labels, cubes }: { camera: Camera; size: { width: number; height: number }; signs: Sign[]; labels: Label[]; cubes: Solid[] }) {
  const screen = ([x, y, z]: Point) => project(camera, x, y, z)
  const found = (id: string) => el.querySelector<HTMLElement>(`[data-sign="${CSS.escape(id)}"] button`)!
  const rects = [...signs]
    .sort((a, b) => a.rank - b.rank)
    .map((sign) => {
      const button = found(sign.id)
      const [x, y] = screen(sign.at)
      const [w, h] = [button.offsetWidth, button.offsetHeight]
      // Поля знака прозрачны: соседним по косой они пересекаться не мешают.
      const [dx, dy] = sign.kind === 'name' || sign.tone ? [0, 0] : [5, 4]
      return { id: sign.id, rect: sign.kind === 'name' ? rectOf(x - 18 - w, y - 9, w, h) : rectOf(x - w / 2 + dx, y + 5 + dy, w - 2 * dx, h - 2 * dy) }
    })
  const kept = keep(rects)
  for (const { id } of rects) found(id).style.visibility = kept.has(id) ? '' : 'hidden'

  const walls: Wall[] = rects.filter((r) => kept.has(r.id)).map((r) => ({ rect: r.rect, hard: true }))
  for (const cube of cubes) {
    const [x, y] = screen(cube.at)
    const half = (cube.side * camera.k) / 2
    walls.push({ rect: rectOf(x - half, y - half * 0.7, half * 2, half * 1.7), owner: cube.id, hard: cube.you })
  }
  // Легенда и кнопки поворота лежат поверх схемы.
  for (const over of el.parentElement!.querySelectorAll<HTMLElement>('.legend, .controls'))
    walls.push({ rect: rectOf(over.offsetLeft, over.offsetTop, over.offsetWidth, over.offsetHeight), hard: true })

  const tags: Tag[] = labels.map((label) => {
    const button = found(label.id)
    const [x, y] = screen(label.at)
    return { id: label.id, x, y, w: button.offsetWidth, h: button.offsetHeight, first: label.tone === 'you' }
  })
  const places = placeLabels(tags, walls, size)
  for (const { id } of tags) {
    const button = found(id)
    const line = button.previousElementSibling as HTMLElement
    const at = places.get(id)
    button.style.visibility = line.style.visibility = at ? '' : 'hidden'
    if (!at) continue
    button.style.bottom = `${at.up}px`
    button.style.left = `${at.dx}px`
    line.style.transform = `scaleY(${at.up})`
  }
}
