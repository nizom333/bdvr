/** Где человек сейчас: раздел, вид и выбранная задача — и путь назад по ним. */
import { computed, ref, watch, type ShallowRef } from 'vue'
import type { View } from '../../core'
import type { FloorKey } from '../../scheme'
import { useHistory } from '../../history'
import type { Tab } from './Nav.vue'
import type { Show } from './Views.vue'

export function usePlace(view: ShallowRef<View | undefined>, ask: (id: string) => unknown, start?: Show) {
  const chosen = ref<Tab>()
  // Пока человек не выбрал сам: очередь, а без неё задачи.
  const tab = computed<Tab>(() => chosen.value ?? (view.value?.progress ? 'queue' : 'tasks'))
  // Пока «Канбана» нет, под ним список.
  const show = ref<Show>(start ?? 'scheme')
  const selected = ref('')
  /** Этаж схемы, на который смотрят: его список занимает место карточки. */
  const floor = ref<FloorKey>()
  watch([tab, show, selected], () => (floor.value = undefined))
  const look = (id: string) => {
    selected.value = id
    ask(id)
  }
  const history = useHistory(
    () => ({ tab: tab.value, show: show.value, selected: selected.value }),
    (place) => {
      chosen.value = place.tab
      show.value = place.show
      if (place.selected !== selected.value) look(place.selected)
    },
  )
  // Выбранную задачу выбирают снова, чтобы вернуться к ней от этажа.
  const select = (id: string) => ((floor.value = undefined), history.visit(() => look(id)))
  return { chosen, tab, show, selected, floor, history, look, select }
}
