/** Где человек уже был: назад и вперёд по экранам и выбранным задачам, ⌘[ и ⌘] тоже. */
import { computed, onBeforeUnmount, onMounted, shallowRef } from 'vue'

export function useHistory<T extends object>(here: () => T, go: (place: T) => void) {
  const trail = shallowRef<{ all: T[]; at: number }>({ all: [], at: -1 })
  const same = (a: T, b: T) => (Object.keys(a) as (keyof T)[]).every((k) => a[k] === b[k])

  /** Переход по воле человека: `change` меняет место, прежнее остаётся позади. */
  function visit(change: () => void) {
    // Пока человек не трогал, место менялось само: позади остаётся то, что он видел последним.
    const before = [...trail.value.all.slice(0, Math.max(trail.value.at, 0)), here()]
    change()
    const next = here()
    const all = same(before.at(-1)!, next) ? [...before, ...trail.value.all.slice(before.length)] : [...before, next]
    trail.value = { all: all.slice(-100), at: Math.min(same(before.at(-1)!, next) ? before.length - 1 : before.length, 99) }
  }

  function step(by: 1 | -1) {
    const { all, at } = trail.value
    const place = all[at + by]
    if (!place) return
    trail.value = { all, at: at + by }
    go(place)
  }

  function key(e: KeyboardEvent) {
    // По коду клавиши, чтобы работало и в русской раскладке.
    const by = e.code === 'BracketLeft' ? -1 : e.code === 'BracketRight' ? 1 : 0
    if (!by || !(e.metaKey || e.ctrlKey)) return
    e.preventDefault()
    step(by)
  }

  onMounted(() => window.addEventListener('keydown', key))
  onBeforeUnmount(() => window.removeEventListener('keydown', key))

  return {
    visit,
    back: () => step(-1),
    forward: () => step(1),
    clear: () => void (trail.value = { all: [], at: -1 }),
    canBack: computed(() => trail.value.at > 0),
    canForward: computed(() => trail.value.at < trail.value.all.length - 1),
  }
}
