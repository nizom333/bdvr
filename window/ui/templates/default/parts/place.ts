export interface Rect {
  left: number
  top: number
  right: number
  bottom: number
}

/** Дальше этого к краю окна всплывающее не подходит. */
const EDGE = 8

/** Где показать всплывающее: под `anchor`, а если там тесно и выше просторнее — над ним. */
export function place(anchor: Rect, size: { width: number; height: number }, view: { width: number; height: number }, gap: number) {
  const below = view.height - anchor.bottom - gap - EDGE
  const above = anchor.top - gap - EDGE
  const down = size.height <= below || below >= above
  const maxHeight = Math.max(down ? below : above, 0)
  const left = Math.max(Math.min(anchor.left, view.width - EDGE - size.width), EDGE)
  const top = down ? anchor.bottom + gap : anchor.top - gap - Math.min(size.height, maxHeight)
  return { left, top, maxHeight }
}
