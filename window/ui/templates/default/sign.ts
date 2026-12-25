/** Значок состояния и его цвет: одни в панели и в списке. */
import type { Mark } from '../../core'

const SIGNS = {
  yours: { tone: 'you', icon: 'question' },
  works: { tone: 'agent', icon: 'code' },
  ready: { tone: 'idle', icon: 'hourglass' },
  waits: { tone: 'idle', icon: 'link' },
  own: { tone: 'idle', icon: 'person' },
  later: { tone: 'idle', icon: 'clock' },
  done: { tone: 'idle', icon: 'check' },
} as const

export function sign({ mark, program }: { mark: Mark; program: boolean }) {
  return mark === 'works' && program ? ({ tone: 'program', icon: 'checks' } as const) : SIGNS[mark]
}
