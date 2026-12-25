/** Поручение ядру: отказ остаётся словами до следующего, а удача — `true`. */
import { ref } from 'vue'
import { refused, type Words } from '../../words'

export function useAttempt(words: Words) {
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
  return { trouble, attempt }
}
