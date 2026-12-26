import { computed, shallowRef } from 'vue'
import type { Core, Demand, Row } from '../../../core'
import type { Words } from '../../../words'
import type { Item } from '../parts/Popup.vue'

/** Меню строки списка: что в нём доступно, говорит сама строка снимка. */
export function useRowMenu(words: () => Words, system: () => Core['system'], act: (what: Demand) => void, copy: (session: string) => void) {
  const target = shallowRef<Row>()

  const items = computed<Item[]>(() => {
    const row = target.value
    if (!row) return []
    const { list, copyCommand } = words()
    // Открывать терминал окно умеет только на Mac.
    const mac: Item[] = system() === 'mac' ? [{ value: 'open', label: list.open, icon: 'session', disabled: !row.session }] : []
    return [
      ...mac,
      { value: 'copy', label: copyCommand, icon: 'copy', disabled: !row.session },
      { value: 'retry', label: list.retry, icon: 'back', disabled: !row.retry, line: true },
      { value: 'defer', label: list.defer, icon: 'later', disabled: !row.defer },
    ]
  })

  function pick(what: string) {
    const row = target.value
    if (!row) return
    if (what === 'retry' && row.retry) act({ do: what, issue: row.id, since: row.retry })
    else if (what === 'defer') act({ do: what, issues: [row.id] })
    else if (row.session && what === 'open') act({ do: 'open', session: row.session })
    else if (row.session) copy(row.session)
  }

  /** Кнопка сессии в строке делает то же, что первый пункт меню. */
  function session(row: Row) {
    target.value = row
    pick(system() === 'mac' ? 'open' : 'copy')
  }

  return { target, items, pick, session }
}
