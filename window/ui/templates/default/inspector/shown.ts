import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue'
import type { Card } from '../../../core'

const KEY = 'inspector'
const WIDTH = 328

/** Спрятан ли инспектор и какой ширины: выбор человека переживает перезапуск окна. */
export function useInspector(card: Readonly<Ref<Card | null>>) {
  const saved = JSON.parse(localStorage.getItem(KEY) ?? '{}') as { hidden?: boolean; width?: number }
  const hidden = ref(saved.hidden ?? false)
  const width = ref(saved.width ?? WIDTH)
  watch([hidden, width], () => localStorage.setItem(KEY, JSON.stringify({ hidden: hidden.value, width: width.value })))

  // Был ли он на экране перед этой отрисовкой: смена выбранной задачи — не появление.
  const there = ref(false)
  watch(
    () => !!card.value && !hidden.value,
    (shown) => {
      if (!shown && hidden.value) there.value = false
      else if (shown) there.value = true
    },
    { flush: 'post' },
  )
  const toggle = () => (hidden.value = !hidden.value)
  const key = (e: KeyboardEvent) => {
    // По `code`: с ⌥ буква приходит другим знаком.
    if (e.code !== 'KeyI' || !e.altKey || !(e.metaKey || e.ctrlKey) || e.repeat) return
    e.preventDefault()
    toggle()
  }
  onMounted(() => window.addEventListener('keydown', key))
  onBeforeUnmount(() => window.removeEventListener('keydown', key))
  return { hidden, width, arrive: computed(() => !there.value), toggle }
}
