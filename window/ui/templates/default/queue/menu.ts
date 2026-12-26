import { computed, inject, shallowRef } from 'vue'
import type { Demand, Row } from '../../../core'
import type { Words } from '../../../words'
import type { Item } from '../parts/Popup.vue'
import { OpenSession } from '../session/inject'

/** Меню строки списка: что в нём доступно, говорит сама строка снимка. */
export function useRowMenu(words: () => Words, act: (what: Demand) => void, copy: (session: string) => void) {
  const target = shallowRef<Row>()
  const open = inject(OpenSession, () => {}, true)

  const items = computed<Item[]>(() => {
    const row = target.value
    if (!row) return []
    const { list, copyCommand } = words()
    return [
      { value: 'open', label: list.open, icon: 'session', disabled: !row.session },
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
    else if (row.session && what === 'open') open(row.id)
    else if (row.session) copy(row.session)
  }

  /** Кнопка сессии в строке делает то же, что первый пункт меню. */
  function session(row: Row) {
    target.value = row
    pick('open')
  }

  return { target, items, pick, session }
}
