/** Где человек сейчас: раздел, вид и выбранная задача — и путь назад по ним. */
import { computed, ref, type ShallowRef } from 'vue'
import type { View } from '../../core'
import { useHistory } from '../../history'
import type { Tab } from './Nav.vue'
import type { Show } from './Views.vue'

export function usePlace(view: ShallowRef<View | undefined>, ask: (id: string) => unknown, start?: Show) {
  const chosen = ref<Tab>()
  // Пока человек не выбрал сам: очередь, а без неё задачи.
  const tab = computed<Tab>(() => chosen.value ?? (view.value?.progress ? 'queue' : 'tasks'))
  // Пока «Схемы» и «Канбана» нет, под всеми тремя список.
  const show = ref<Show>(start ?? 'list')
  const selected = ref('')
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
  return { chosen, tab, show, selected, history, look, select: (id: string) => history.visit(() => look(id)) }
}
