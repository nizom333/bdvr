import { ref } from 'vue'
import { refused, type Words } from '../../../words'

/** Поручение в пути: пока идёт, кнопки это показывают, а отказ остаётся словами. */
export function useTell(words: Words) {
  const busy = ref(false)
  const trouble = ref('')
  async function tell(what: () => Promise<void>) {
    if (busy.value) return false
    busy.value = true
    trouble.value = ''
    try {
      await what()
      return true
    } catch (e) {
      trouble.value = refused(words, e)
      return false
    } finally {
      busy.value = false
    }
  }
  return { busy, trouble, tell }
}
