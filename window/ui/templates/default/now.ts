import { readonly, ref } from 'vue'

const at = ref(Date.now())
const tick = () => {
  if (!document.hidden) at.value = Date.now()
}
// Минуты в снимке не идут сами; в скрытом окне считать их некому.
setInterval(tick, 5000)
document.addEventListener('visibilitychange', tick)

export const now = readonly(at)
