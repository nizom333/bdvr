import type { Forecast, Row, Start } from '../../../core'
import type { Words } from '../../../words'
import { clock } from '../queue/clock'

/** Подписи строк ещё не начатого: когда задача пойдёт по прогнозу и после каких. */
export function said(start: Start, forecast: Forecast | null, words: Words, now: number): Row[] {
  const spans = forecast?.places.flat() ?? []
  return start.view.queue.map((row) => {
    if (start.unclear.includes(row.id)) return { ...row, words: words.start.skips, warn: true }
    const mine = spans.filter((s) => 'task' in s.what && s.what.task === row.id)
    if (!mine.length) return row
    const from = Math.max(Date.parse(mine[0]!.from.at), now + mine[0]!.from.after * 1000)
    const last = mine.at(-1)!.to
    const range = `${clock(from, words)}–${clock(Math.max(Date.parse(last.at), now + last.after * 1000), words)}`
    const after = row.waits_for.length ? words.start.after(row.waits_for.join(words.start.and)) : ''
    return { ...row, words: [range, after].filter(Boolean).join(', ') }
  })
}
