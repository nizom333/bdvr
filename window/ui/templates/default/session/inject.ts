/** Что нужно местам далеко от сессии: открыть её и не ответить на вопрос дважды. */
import type { InjectionKey } from 'vue'

/** Открыть сессию задачи в окне. */
export const OpenSession: InjectionKey<(issue: string) => void> = Symbol('open-session')

/** Открыть задачу отдельным окном; `from` — нажатое, из него окно растёт. */
export const OpenTask: InjectionKey<(issue: string, from?: Element) => void> = Symbol('open-task')

/** Отвеченные вопросы: карточка и терминал шлют одно поручение, и второй раз оно не уходит. */
export const Answered: InjectionKey<Set<string>> = Symbol('answered')
