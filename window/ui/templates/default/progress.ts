/** Что идущая задача говорит о себе и какая доля шага прошла. */
import { minutes, moment, type Ahead, type Now } from '../../core'
import type { Words } from '../../words'
import type { Part } from './parts/Bar.vue'

export function progress(task: Now, ahead: Ahead | undefined, words: Words, now: number): { said: string; bar?: Part[] } {
  const spent = minutes(task.time, now)
  const left = task.mark === 'works' && ahead ? Math.ceil((moment(ahead.to, now) - now) / 60_000) : 0
  // Без прогноза долю не назвать: тогда только сколько шаг уже идёт.
  if (left <= 0) return { said: `${task.words}, ${words.minutes(spent)}` }
  const done = spent / (spent + left)
  return {
    said: `${task.words}, ${words.left(words.minutes(left))}`,
    bar: [
      { tone: task.program ? 'program' : 'agent', size: done },
      { tone: 'track', size: 1 - done },
    ],
  }
}
