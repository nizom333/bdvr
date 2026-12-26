/** Изменения задачи или эпика перед слиянием: одни на карточку и на лист, чтобы отметки не расходились. */
import { computed, reactive, ref, shallowRef, watch } from 'vue'
import type { Core, Review, ReviewFile } from '../../../core'
import { refused, type Words } from '../../../words'

export type Shown = ReturnType<typeof useReview>

/** `stamp` меняется, когда остановка стала другой: тогда читается заново. */
export function useReview(core: Core, words: Words, path: () => string, issue: () => string | undefined, stamp: () => unknown) {
  const review = shallowRef<Review>()
  const trouble = ref('')
  let asked = 0
  async function load() {
    const turn = ++asked
    const id = issue()
    if (!id) return void (review.value = undefined)
    try {
      const got = await core.review(path(), id)
      if (turn === asked) [review.value, trouble.value] = [got, '']
    } catch (e) {
      if (turn === asked) [review.value, trouble.value] = [undefined, refused(words, e)]
    }
  }
  watch(
    () => `${path()}\n${issue()}\n${stamp()}`,
    () => ((review.value = undefined), load()),
    { immediate: true },
  )
  const places = computed(() => review.value?.files.filter((f) => f.place) ?? [])
  const unread = computed(() => places.value.filter((f) => !f.read).length)
  return reactive({ review, trouble, places, unread, issue: computed(issue), load })
}

export const nameOf = (path: string) => path.slice(path.lastIndexOf('/') + 1)

export function reasonOf(words: Words, file: ReviewFile) {
  const place = file.place
  if (!place) return ''
  return place.rule === 'advised' ? (place.why ?? '') : words.read.reasons[place.rule]
}

/** «15-29» у ревью — на странице с длинным тире. */
export const rangeOf = (file: ReviewFile) => file.place?.lines?.replace('-', '–') ?? ''
