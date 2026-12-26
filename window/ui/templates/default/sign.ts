/** Значок состояния и его цвет: одни в панели и в списке. */
import type { Mark } from '../../core'

const SIGNS = {
  yours: { tone: 'you', icon: 'ask' },
  works: { tone: 'agent', icon: 'code' },
  ready: { tone: 'idle', icon: 'wait' },
  waits: { tone: 'idle', icon: 'blocked' },
  own: { tone: 'idle', icon: 'self' },
  later: { tone: 'idle', icon: 'later' },
  done: { tone: 'idle', icon: 'done' },
} as const

export function sign({ mark, program, mine }: { mark: Mark; program: boolean; mine?: object | null }) {
  // «Делаю сам»: задача у человека, но очередь его не торопит.
  if (mine) return { tone: 'mine', icon: 'self' } as const
  return mark === 'works' && program ? ({ tone: 'program', icon: 'test' } as const) : SIGNS[mark]
}
