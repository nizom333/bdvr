import type { Words } from '../../../words'

export const clock = (at: string | number, words: Words) => new Date(at).toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' })
