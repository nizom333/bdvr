/** Порядок ждущих: что показать, о чём попросить очередь и как это сделать мышью или клавишами. */
import { computed, nextTick, ref, shallowRef, watch } from 'vue'
import type { Demand, Row, View } from '../../../core'
import { move } from '../../../motion'
import { refused, type Words } from '../../../words'
import { columns, moved } from './columns'

export function useReorder(view: () => View, words: Words, tell: (what: Demand) => Promise<void>, seen: Map<string, DOMRect>) {
  /** Порядок ждущих, о котором попросили: очередь прочтёт его не сразу. */
  const order = shallowRef<string[]>([])
  const stand = computed(() => columns(view().queue, order.value))
  const ids = (rows: Row[]) => rows.map((r) => r.id).join()
  // Снимок показал то же, что и мы, — своё больше не держим.
  watch(view, () => ids(columns(view().queue).wait) === ids(stand.value.wait) && (order.value = []))

  const trouble = ref('')
  async function attempt(what: () => Promise<void>) {
    trouble.value = ''
    try {
      await what()
      return true
    } catch (e) {
      trouble.value = refused(words, e)
      return false
    }
  }

  /** `false` — переставить нельзя или некуда. */
  function reorder(id: string, to: number) {
    const result = moved(stand.value.wait, id, to)
    if (!result) return false
    if ('blocker' in result) {
      trouble.value = words.outrun(result.task.number, result.blocker.number)
      return false
    }
    order.value = result.order
    void attempt(() => tell({ do: 'order', issues: result.order })).then((sent) => sent || (order.value = []))
    return true
  }

  async function step(e: KeyboardEvent, id: string, by: number) {
    const at = stand.value.wait.findIndex((r) => r.id === id)
    const button = e.target as HTMLElement
    if (!reorder(id, at + by)) return
    await nextTick()
    // Переставленный узел теряет фокус.
    button.focus()
  }

  /** Тащим указателем, а не HTML5: в окне Tauri его события забирает система. */
  function drag(e: PointerEvent, id: string) {
    if (e.button !== 0) return
    const el = e.currentTarget as HTMLElement
    const start = e.clientY
    let dragged = false
    const over = (m: PointerEvent) => {
      if (!dragged && Math.abs(m.clientY - start) < 4) return
      dragged = true
      el.classList.add('dragged')
      el.style.transform = `translateY(${m.clientY - start}px)`
    }
    const end = async (up: PointerEvent) => {
      window.removeEventListener('pointermove', over)
      window.removeEventListener('pointerup', end)
      window.removeEventListener('pointercancel', end)
      if (!dragged) return
      // Отпускание после переноса — не нажатие на карточку.
      const swallow = (click: Event) => click.stopPropagation()
      el.addEventListener('click', swallow, { capture: true })
      setTimeout(() => el.removeEventListener('click', swallow, { capture: true }))
      const others = [...el.parentElement!.children].filter((c) => c !== el)
      const to = others.filter((c) => c.getBoundingClientRect().top + c.getBoundingClientRect().height / 2 < up.clientY).length
      const from = el.getBoundingClientRect()
      el.style.transform = ''
      el.classList.remove('dragged')
      seen.set(id, from)
      if (up.type === 'pointercancel' || !reorder(id, to)) {
        seen.delete(id)
        move(el, from)
      }
    }
    window.addEventListener('pointermove', over)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', end)
  }

  return { stand, trouble, attempt, step, drag }
}
