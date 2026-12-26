import type { Card, Mode, Row } from '../../../core'
import type { IconName } from '../Icon.vue'

export const ICONS = { auto: 'auto', stop: 'stop', step: 'steps', mine: 'self' } as const satisfies Record<Mode, IconName>

/** Знак остановки на пути: задачу, что и так встаёт, отпускает, свободную — останавливает. */
export const toggled = (card: Card, always: boolean): Mode | 'rule' => (!card.stop ? 'stop' : always || !card.own ? 'auto' : 'rule')

/** Ждёт согласия на план: знак «перед кодом» у «по шагам» виден, только пока плана не приняли. */
export const showsPlan = (row: Row) => row.mode === 'step' && row.mark === 'yours' && row.step === 0 && !row.asks && row.stops.includes('code')
