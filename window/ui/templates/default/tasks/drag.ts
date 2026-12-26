/** Перенос карточки указателем: не HTML5 — в окне Tauri его события забирает система. */
import { move } from '../../../motion'
import type { Mark } from '../../../core'

/** `drop` получает колонку под указателем и место в ней; `false` — карточка едет обратно. */
export function drag(e: PointerEvent, board: HTMLElement, seen: Map<string, DOMRect>, drop: (to: Mark, at: number) => boolean) {
  if (e.button !== 0) return
  const el = e.currentTarget as HTMLElement
  const [x, y] = [e.clientX, e.clientY]
  let dragged = false
  const over = (m: PointerEvent) => {
    if (!dragged && Math.hypot(m.clientX - x, m.clientY - y) < 4) return
    dragged = true
    el.classList.add('dragged')
    el.style.transform = `translate(${m.clientX - x}px,${m.clientY - y}px)`
  }
  const end = (up: PointerEvent) => {
    window.removeEventListener('pointermove', over)
    window.removeEventListener('pointerup', end)
    window.removeEventListener('pointercancel', end)
    if (!dragged) return
    // Отпускание после переноса — не нажатие на карточку.
    const swallow = (click: Event) => click.stopPropagation()
    el.addEventListener('click', swallow, { capture: true })
    setTimeout(() => el.removeEventListener('click', swallow, { capture: true }))
    const target = [...board.querySelectorAll<HTMLElement>('[data-column]')].find((c) => {
      const box = c.getBoundingClientRect()
      return up.clientX >= box.left && up.clientX <= box.right
    })
    const others = [...(target?.querySelectorAll('[data-id]') ?? [])].filter((c) => c !== el)
    const at = others.filter((c) => c.getBoundingClientRect().top + c.getBoundingClientRect().height / 2 < up.clientY).length
    const from = el.getBoundingClientRect()
    el.style.transform = ''
    el.classList.remove('dragged')
    seen.set(el.dataset.id!, from)
    if (up.type === 'pointercancel' || !target || !drop(target.dataset.column as Mark, at)) {
      seen.delete(el.dataset.id!)
      move(el, from)
    }
  }
  window.addEventListener('pointermove', over)
  window.addEventListener('pointerup', end)
  window.addEventListener('pointercancel', end)
}
