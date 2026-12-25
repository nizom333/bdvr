import type { Ask, Demand } from '../../../core'
import type { Words } from '../../../words'

/** Вариант карточки: название, чем обернётся, и что сделать по нажатию. */
export interface Choice {
  name: string
  about: string
  off: boolean
  pick: () => void
}

/** Варианты сессии, а у непройденной проверки — готовые выходы из неё. */
export function choicesOf(ask: Ask, issue: string, words: Words, send: (what: Demand) => void): Choice[] {
  // Первая строка варианта — сам выбор, остальное — чем он обернётся.
  const said = ask.options.map((text) => {
    const [name = '', ...rest] = text.split('\n')
    return { name, about: rest.join(' '), off: !ask.answers, pick: () => send({ do: 'answer', issue, text }) }
  })
  if (ask.kind !== 'check' || !ask.since) return said
  const since = ask.since
  const millions = (tokens: number) => new Intl.NumberFormat(words.locale, { maximumFractionDigits: 1 }).format(tokens / 1e6)
  const exit = (name: string, about: string, what: Demand) => ({ name, about, off: false, pick: () => send(what) })
  const { stronger, criterion } = ask
  return [
    ...said,
    ...(stronger
      ? [exit(words.stronger(stronger.model), words.strongerAbout(stronger.tokens === null ? null : millions(stronger.tokens)), { do: 'stronger', issue, since })]
      : []),
    ...(criterion ? [exit(words.unmet, criterion, { do: 'unmet', issue, since, what: criterion })] : []),
  ]
}
