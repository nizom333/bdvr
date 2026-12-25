/** Где человек сейчас: раздел, вид и выбранная задача — и путь назад по ним. */
import { computed, nextTick, ref, type ShallowRef } from 'vue'
import type { View } from '../../core'
import { useHistory } from '../../history'
import type { Tab } from './Nav.vue'
import type { Show } from './Views.vue'

export function usePlace(view: ShallowRef<View | undefined>, ask: (id: string) => unknown, start?: Show) {
  const chosen = ref<Tab>()
  // Пока человек не выбрал сам: очередь, а без неё задачи.
  const tab = computed<Tab>(() => chosen.value ?? (view.value?.progress ? 'queue' : 'tasks'))
  // Пока «Схемы» нет, под ней список; он же открыт первым.
  const show = ref<Show>(start ?? 'list')
  const board = computed(() => tab.value === 'queue' && show.value === 'board')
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
  // Поиск живёт в списке: с доски ведём туда.
  async function toList() {
    if (!board.value) return
    history.visit(() => (show.value = 'list'))
    await nextTick()
  }
  return { chosen, tab, show, board, toList, selected, history, look, select: (id: string) => history.visit(() => look(id)) }
}
