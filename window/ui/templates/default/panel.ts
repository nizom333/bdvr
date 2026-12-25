/** Ширина и сжатие левой панели: своё у каждого компьютера, в снимок очереди не идёт. */
import { computed, onMounted, onUnmounted, ref } from 'vue'

export const WIDTH = 244
const MIN = 200
const MAX = 360
/** Уже этого окну не хватает на полную панель. */
const NARROW = 1100
const KEY = 'panel'

function saved(): { width: number; folded: boolean } {
  try {
    const { width, folded } = JSON.parse(localStorage.getItem(KEY) ?? '{}')
    return { width: typeof width === 'number' ? clamp(width) : WIDTH, folded: folded === true }
  } catch {
    return { width: WIDTH, folded: false }
  }
}

const clamp = (width: number) => Math.min(Math.max(width, MIN), MAX)

export function usePanel() {
  const start = saved()
  const width = ref(start.width)
  const folded = ref(start.folded)
  const narrow = ref(window.innerWidth < NARROW)
  // Развёрнутая в узком окне остаётся такой, пока окно не станет широким или снова узким.
  const forced = ref<boolean>()
  const compact = computed(() => (narrow.value ? (forced.value ?? true) : folded.value))

  const keep = () => localStorage.setItem(KEY, JSON.stringify({ width: width.value, folded: folded.value }))

  function toggle() {
    if (narrow.value) forced.value = !compact.value
    else {
      folded.value = !folded.value
      keep()
    }
  }

  /** Край тянут: уже половины наименьшей ширины — значит, сжимают до значков. */
  function drag(to: number) {
    if ((to < MIN / 2) !== compact.value) toggle()
    if (!compact.value) width.value = clamp(to)
    keep()
  }

  function grab(e: PointerEvent) {
    ;(e.currentTarget as Element).setPointerCapture(e.pointerId)
  }

  function pull(e: PointerEvent) {
    const edge = e.currentTarget as Element
    if (edge.hasPointerCapture?.(e.pointerId)) drag(e.clientX - edge.parentElement!.getBoundingClientRect().left)
  }

  function reset() {
    width.value = WIDTH
    folded.value = false
    forced.value = undefined
    keep()
  }

  function resized() {
    const now = window.innerWidth < NARROW
    if (now !== narrow.value) forced.value = undefined
    narrow.value = now
  }

  function key(e: KeyboardEvent) {
    if (!e.ctrlKey || !e.metaKey || e.code !== 'KeyS') return
    e.preventDefault()
    toggle()
  }

  onMounted(() => {
    window.addEventListener('resize', resized)
    window.addEventListener('keydown', key)
  })
  onUnmounted(() => {
    window.removeEventListener('resize', resized)
    window.removeEventListener('keydown', key)
  })

  return { width, compact, toggle, grab, pull, reset }
}
