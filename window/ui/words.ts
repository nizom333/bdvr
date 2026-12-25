/** Все тексты страницы. Слова о задачах приходят из программы готовыми. */
export const ru = {
  locale: 'ru',
  project: 'Проект',
  now: 'Сейчас',
  wholeQueue: 'Вся очередь',
  noQueue: 'Очереди нет',
  stopped: 'очередь не идёт',
  idle: 'Никто не работает',
  reading: 'Читаю задачи…',
  noProjects: 'Проектов с очередью пока нет. Начните её в папке проекта:',
  limit: 'Лимит подписки',
  fiveHours: '5 часов',
  week: 'Неделя',
  resets: (time: string) => `5 часов обновятся в ${time}`,
  of: (done: number, total: number) => `${done} из ${total}`,
  done: (done: number, total: number) => `сделано ${done} из ${total}`,
  minutes: (count: number) => (count < 60 ? `${count}\u00a0мин` : `${Math.floor(count / 60)}\u00a0ч ${count % 60}\u00a0мин`),
}

export type Words = typeof ru

export const en: Words = {
  locale: 'en',
  project: 'Project',
  now: 'Now',
  wholeQueue: 'Whole queue',
  noQueue: 'No queue',
  stopped: 'the queue is not running',
  idle: 'Nobody is working',
  reading: 'Reading tasks…',
  noProjects: 'No projects with a queue yet. Start one in a project folder:',
  limit: 'Subscription limit',
  fiveHours: '5 hours',
  week: 'Week',
  resets: (time) => `5-hour limit resets at ${time}`,
  of: (done, total) => `${done} of ${total}`,
  done: (done, total) => `${done} of ${total} done`,
  minutes: (count) => (count < 60 ? `${count}\u00a0min` : `${Math.floor(count / 60)}\u00a0h ${count % 60}\u00a0min`),
}

/** Не русский — английский. */
export const words = (language: string): Words => (/^ru\b/i.test(language) ? ru : en)
