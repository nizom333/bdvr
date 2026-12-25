/** Карточки переезжают: запоминаем, где их видели до перерисовки, и ведём оттуда. */
import { onBeforeUpdate, onUpdated, type ShallowRef } from 'vue'
import { move } from '../../../motion'

/** Звать в компоненте доски. В вернувшееся кладут место, откуда блок поедет вместо увиденного. */
export function useFly(board: Readonly<ShallowRef<HTMLElement | null>>) {
  const seen = new Map<string, DOMRect>()
  const cards = () => [...(board.value?.querySelectorAll<HTMLElement>('[data-id]') ?? [])]
  onBeforeUpdate(() => {
    for (const el of cards()) if (!seen.has(el.dataset.id!)) seen.set(el.dataset.id!, el.getBoundingClientRect())
  })
  onUpdated(() => {
    for (const el of cards()) {
      const from = seen.get(el.dataset.id!)
      if (from) move(el, from)
    }
    seen.clear()
  })
  return seen
}
