/** Поручение ядру: отказ остаётся словами до следующего. */
import { ref } from 'vue'
import { refused, type Words } from '../../words'

export function useAttempt(words: Words) {
  const trouble = ref('')
  async function attempt(what: () => Promise<void>) {
    trouble.value = ''
    try {
      await what()
    } catch (e) {
      trouble.value = refused(words, e)
    }
  }
  return { trouble, attempt }
}
