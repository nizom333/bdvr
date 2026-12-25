import { computed, inject, provide, readonly, ref, type InjectionKey, type Ref } from 'vue'

const at = ref(Date.now())
const tick = () => {
  if (!document.hidden) at.value = Date.now()
}
// Минуты в снимке не идут сами; в скрытом окне считать их некому.
setInterval(tick, 5000)
document.addEventListener('visibilitychange', tick)

export const now = readonly(at)

const CLOCK: InjectionKey<Readonly<Ref<number>>> = Symbol('clock')

/** Часы части окна: настоящие, а под пущенным временем — прогноза. */
export const useNow = () => inject(CLOCK, now)

export function provideNow(shown: () => number | null) {
  provide(CLOCK, computed(() => shown() ?? now.value))
}
