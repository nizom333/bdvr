import { onBeforeUnmount, onMounted } from 'vue'
import type { Row } from '../../../core'
import { reveal } from '../../../visible'

interface List {
  rows: Row[]
  selected: string
  scroller: HTMLElement | null
  height: number
  pitch: number
}

/** Стрелки выбирают задачу, Enter открывает её карточку, Escape убирает поиск. */
export function useListKeys(list: () => List, select: (id: string, top: number) => void, open: (id: string) => void, escape: () => void) {
  function step(by: 1 | -1) {
    const { rows, selected, scroller, height, pitch } = list()
    const now = rows.findIndex((r) => r.id === selected)
    const at = now < 0 ? 0 : Math.min(Math.max(now + by, 0), rows.length - 1)
    const next = rows[at]
    if (!next || !scroller) return
    scroller.scrollTop = reveal(at, scroller.scrollTop, scroller.clientHeight || height, pitch)
    select(next.id, scroller.scrollTop)
  }

  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') escape()
    // В своих словах ответа стрелки двигают курсор, а открытое меню ходит по пунктам само.
    if (e.defaultPrevented || e.target instanceof HTMLTextAreaElement || e.metaKey || e.altKey || e.ctrlKey) return
    const { selected } = list()
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      step(e.key === 'ArrowDown' ? 1 : -1)
    } else if (e.key === 'Enter' && selected && !(e.target instanceof Element && e.target.closest('button, input, a'))) {
      open(selected)
    }
  }

  onMounted(() => window.addEventListener('keydown', key))
  onBeforeUnmount(() => window.removeEventListener('keydown', key))
}
