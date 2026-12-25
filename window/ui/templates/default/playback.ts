/** Часы шкалы и «Пустить время»: показанный момент идёт по прогнозу, пока человек не нажмёт что угодно. */
import { computed, onBeforeUnmount, ref, watch, type ShallowRef } from 'vue'
import type { View } from '../../core'
import { foreseen, timeline } from '../../timeline'
import type { Words } from '../../words'
import { now } from './now'

/** Сама черта «сейчас» идёт не чаще. */
const PACE = 15_000
/** Как в макете: минута прогноза за четверть секунды, а дальний прогноз — не дольше двухсот шагов. */
const TICK = 260
const STEPS = 200
const MODIFIERS = ['Shift', 'Control', 'Alt', 'Meta']
const PRESSES = ['pointerdown', 'click', 'contextmenu', 'keydown'] as const

export function usePlayback(view: ShallowRef<View | undefined>, words: Words) {
  const clock = ref(now.value)
  /** `null` — настоящее. */
  const at = ref<number | null>(null)
  let timer: ReturnType<typeof setInterval> | undefined
  /** Что над шкалой: под пущенным временем — очередь, какой она станет. */
  const shown = computed(() => (view.value && at.value !== null ? foreseen(view.value, clock.value, at.value, words.timeline.says) : view.value))

  // Под пущенным временем настоящее стоит: прогноз считается от одного момента.
  watch(now, (fresh) => {
    if (at.value === null && fresh - clock.value >= PACE) clock.value = fresh
  })

  // Новый снимок — уже не «сама»: черта встаёт на его время.
  watch(view, () => {
    if (at.value === null) clock.value = Date.now()
  })

  function stop() {
    clearInterval(timer)
    for (const type of PRESSES) window.removeEventListener(type, press, true)
    at.value = null
  }

  /** Нажатое под прогнозом ничего не делает: только возвращает настоящее. */
  function press(e: Event) {
    const key = e instanceof KeyboardEvent ? e : null
    if (key && MODIFIERS.includes(key.key)) return
    // Сочетания системы (⌘Q, ⌘W) пусть работают.
    if (!key?.metaKey && !key?.ctrlKey) e.preventDefault()
    e.stopPropagation()
    // За нажатой кнопкой мыши придёт `click`: вернись мы раньше, он бы сработал по настоящему.
    if (e.type !== 'pointerdown') stop()
  }

  function play() {
    if (!view.value?.forecast) return
    stop()
    const from = clock.value
    const { lanes, you, end, finish } = timeline(view.value, from)
    const far = Math.min(Math.max(end ?? from, ...[...lanes.flat(), ...you].map((bar) => bar.to)), finish)
    const step = Math.max(60_000, (far - from) / STEPS)
    at.value = from
    timer = setInterval(() => {
      if (document.hidden) return
      at.value = Math.min(at.value! + step, far)
      if (at.value >= far) clearInterval(timer)
    }, TICK)
    for (const type of PRESSES) window.addEventListener(type, press, true)
  }

  watch(() => view.value?.project, stop)
  onBeforeUnmount(stop)
  return { clock, at, shown, play, stop }
}
