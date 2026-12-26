/** Выбор нескольких строк: порядок в `chosen` — порядок щелчков, первой названной и объединяют. */
export interface Picked {
  chosen: string[]
  /** Откуда тянут выбор с ⇧. */
  anchor: string
  /** Где стоят стрелки. */
  cursor: string
}

export const only = (id: string): Picked => ({ chosen: id ? [id] : [], anchor: id, cursor: id })

/** ⌘: добавить или убрать одну. */
export function toggled(now: Picked, id: string): Picked {
  const chosen = now.chosen.includes(id) ? now.chosen.filter((c) => c !== id) : [...now.chosen, id]
  return { chosen, anchor: id, cursor: id }
}

/** ⇧: всё от якоря до названной, начиная с якоря. */
export function ranged(now: Picked, id: string, ids: string[]): Picked {
  const from = ids.indexOf(now.anchor)
  const to = ids.indexOf(id)
  if (from < 0 || to < 0) return only(id)
  const chosen = ids.slice(Math.min(from, to), Math.max(from, to) + 1)
  return { chosen: from > to ? chosen.reverse() : chosen, anchor: now.anchor, cursor: id }
}

/** Соседняя строка; без выбранной — первая. */
export function near(ids: string[], cursor: string, step: 1 | -1): string | undefined {
  const at = ids.indexOf(cursor)
  return ids[at < 0 ? 0 : Math.min(Math.max(at + step, 0), ids.length - 1)]
}
