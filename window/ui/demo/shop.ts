/** Данные макета: проект shop, эпик «Оплата картой». Поля те же, что у настоящего снимка, и проверяет их тот же компилятор. */
import type { Card, DiffLine, Moment, Review, ReviewFile, NewForm, Row, Step, Fix, View, Start, Target } from '../core'
import { starting } from './start'
import { busy, limited, quiet } from './schedule'

export interface Screen {
  /** Образец экрана «Начать»: чей он и что о нём ответила программа. */
  starts?: Target
  ahead?: Start
  view: View
  /** Карточки задач, которые можно открыть. */
  cards: Record<string, Card>
  /** Разница перед слиянием и строки её файлов. */
  review?: Review
  lines?: Record<string, DiffLine[]>
  /** На образце лист изменений уже открыт. */
  reading?: boolean
  /** Под каким из трёх видов очереди снят образец. */
  start?: 'scheme' | 'board' | 'list'
  /** Задача, открытая на образце, если это не первая ждущая. */
  first?: string
  /** На образце инспектор спрятан. */
  hidden?: boolean
  /** Образец снят в разделе задач с этими выбранными. */
  tasks?: string[]
  /** Образец задач досками и то, что в них мешает очереди. */
  kanban?: boolean
  fixes?: Fix[]
  /** Образец с открытой сессией этой задачи: рядом со списком или на весь экран. */
  session?: 'split' | 'full'
  /** Образец без меню и рабочего стола вокруг: на весь экран их не видно. */
  bare?: boolean
  /** Сессия этой задачи отдельным окном поверх образца. */
  popped?: string
  /** То окно — самой задачи, а не сессии. */
  task?: boolean
  /** Образец снят на форме новой задачи: что в ней набрано и что ответила программа. */
  create?: { kind: 'task' | 'bug'; title: string; details?: string; urgent?: boolean; form: NewForm; soon: [Moment, Moment] }
}

const NAMES = ['code', 'check', 'accept', 'merge', 'review', 'run', 'base', 'release', 'live'] as const

/** `step` — как у `Row`: шаги до него пройдены, на нём задача стоит. */
const path = (step: number | null, mark: Row['mark']): Step[] =>
  NAMES.map((name, i) => ({
    name,
    state: step === null || i > step || (step === 4 && i === 4) ? 'ahead' : i < step ? 'done' : mark === 'yours' ? 'you' : 'now',
    from: null,
    to: null,
    time: { secs: 0, since: null },
  }))

const row = (
  n: number,
  title: string,
  mark: Row['mark'],
  words: string,
  complexity: Row['complexity'],
  step: Row['step'] = null,
  program = false,
  more: Partial<Row> = {},
): Row => ({ id: `shop-pay.${n}`, number: `${n}`, title, mark, words, complexity, depth: 0, program, step, steps: path(step, mark),
  waits_for: [], risky: false, bug: false, stop: false, mode: more.stop ? 'stop' : 'auto', own: !!more.stop, epic: null, groups: [], session: null, retry: null, defer: false, stops: [], asks: false, paused: null, mine: null, take: false, ...more })

const paid = [row(1, 'Подключить банк', 'done', 'готово', 'medium', 4), row(2, 'Форма оплаты', 'done', 'готово', 'hard', 4)]
const refund = row(3, 'Возврат денег', 'yours', 'ждёт вашего ответа', 'hard', 0, false, { risky: true, stops: ['merge'], asks: true })
const history = row(5, 'История платежей', 'works', 'идут тесты', 'medium', 1, true, { session: 'ef56' })
const receipt = row(4, 'Письмо с чеком', 'works', 'пишет код', 'medium', 0, false, { session: 'cd34' })
const retry = row(6, 'Повтор платежа', 'ready', 'ждёт свободного места', 'simple', null, false, { stops: ['merge'], risky: true })
const report = row(7, 'Отчёт бухгалтеру', 'waits', 'ждёт задачу 5', 'medium', null, false, { waits_for: [history.id], stops: ['merge'], risky: true })

const ahead = (time: string) => ({ at: `2026-12-24T${time}:00+05:00`, after: 0 })

const card: Card = {
  id: refund.id,
  number: refund.number,
  title: refund.title,
  mark: 'yours',
  program: false,
  complexity: 'hard',
  risky: true,
  after: [],
  before: [],
  words: refund.words,
  step: 0,
  time_here: { secs: 840, since: null },
  ask: {
    kind: 'question',
    retry: false,
    since: '2026-12-24T14:07:00+05:00',
    title: 'Возвращать деньги сразу или после проверки менеджером?',
    details: 'Возврат уже работает, осталось решить, кто его подтверждает.',
    options: ['Сразу\nПокупатель доволен, но ошибочный возврат не остановить', 'После проверки\nБезопаснее, но ждать придётся до одного дня'],
    answers: true,
    stronger: null,
    criterion: null,
    auto: null,
  },
  sent: false,
  session: 'ab12',
  model: null,
  planned: { model: 'opus', effort: 'medium' },
  started: true,
  stop: true,
  mode: 'stop',
  own: true,
  tokens: null,
  report: 'Возврат написан и покрыт тестами, осталось решить, кто его подтверждает.',
  changes: { branch: 'shop-pay.3', files: [{ path: 'app/Services/Refund.php', added: 46, removed: 2 }] },
  time: null,
  criteria: ['Возврат из карточки заказа, полный и частичный', 'Больше оплаченного вернуть нельзя', 'Повторное нажатие не отдаёт деньги второй раз'],
  doing: [],
  events: [
    { at: '2026-12-24T14:18:00+05:00', text: 'Задача 5 сдана, идёт проверка', by: 'program' },
    { at: '2026-12-24T14:09:00+05:00', text: 'Задача 4 началась: sonnet', by: 'agent' },
    { at: '2026-12-24T14:07:00+05:00', text: 'Задача 3 спрашивает вас', by: 'you' },
  ],
}

const view: View = {
  project: 'shop',
  edited: 0,
  running: true,
  paused: false,
  resume: null,
  accept: false,
  always: false,
  road: { epic: true, base: 'develop', live: 'main', stops: ['base', 'live'], branch: 'shop-pay-integration' },
  unreleased: [
    { epic: 'Личный кабинет', bugs: 0, since: '2026-12-24T01:38:00+05:00' },
    { epic: null, bugs: 4, since: '2026-12-23T11:00:00+05:00' },
  ],
  version: { current: '1.8.0', next: '1.9.0' },
  land: null,
  card: null,
  reading: false,
  progress: { title: 'Оплата картой', parts: [2, 0, 1, 2, 2] },
  now: [
    { id: refund.id, title: refund.title, mark: 'yours', words: 'спрашивает', program: false, time: { secs: 840, since: null }, session: 'ab12' },
    { id: receipt.id, title: receipt.title, mark: 'works', words: 'пишет код', program: false, time: { secs: 180, since: null }, session: 'cd34' },
    { id: history.id, title: history.title, mark: 'works', words: 'идут тесты', program: true, time: { secs: 120, since: null }, session: 'ef56' },
  ],
  queue: [...paid, refund, receipt, history, retry, report],
  done: [],
  sections: [
    { mark: 'yours', name: 'Ждут вас', count: 1, rows: [refund] },
    { mark: 'works', name: 'Идут', count: 2, rows: [receipt, history] },
    { mark: 'waits', name: 'Ждут других', count: 2, rows: [retry, report] },
  ],
  five_hours: { used: 42, resets: '2026-12-24T16:40:00+05:00' },
  week: { used: 61, resets: '2026-12-25T15:20:00+05:00' },
  troubles: [],
  places: [],
  asked: [],
  forecast: {
    places: [
      [{ kind: 'agent', what: { task: receipt.id }, from: ahead('14:21'), to: ahead('14:24'), rough: false }],
      [{ kind: 'program', what: { task: history.id }, from: ahead('14:21'), to: ahead('14:23'), rough: false }],
    ],
    person: [],
    end: ahead('16:25'),
    rough: false,
  },
  next: [
    { epic: true, id: 'shop-search', title: 'Поиск по каталогу', left: 5, start: ahead('16:25') },
    { epic: false, id: 'rel', title: 'rel', left: 3, start: ahead('18:03') },
    { epic: false, id: 'tidy', title: 'tidy', left: 4, start: ahead('18:43') },
  ],
  chain: true,
}

const minutes = (count: number) => ({ secs: count * 60, since: null })
const step = (name: Step['name'], state: Step['state'], spent = 0): Step => ({ name, state, from: null, to: null, time: minutes(spent) })
const LATER: Step['name'][] = ['review', 'run', 'base', 'release', 'live']
const track = (now: Step['state'], name: 'code' | 'check' = 'code'): Step[] => [
  step('code', name === 'code' ? now : 'done', name === 'code' ? (now === 'now' ? 19 : 14) : 15),
  step('check', name === 'check' ? now : 'ahead', 3),
  step('accept', 'ahead'),
  step('merge', 'ahead'),
  ...LATER.map((later) => step(later, 'ahead')),
]

/** Раздел «Задачи» с тремя выбранными. */
function tasks(): Screen {
  const task = (number: string, title: string, mark: Row['mark'], words: string, complexity: Row['complexity'], more: Partial<Row> = {}): Row => ({
    ...row(0, title, mark, words, complexity, null, false, more),
    id: `shop-${number}`,
    number,
  })
  const at = (step: number, program = false) => ({ step, program })
  const stop = { stop: true }
  const money = { stop: true, risky: true }
  const sections: [Row['mark'], string, Row[]][] = [
    ['yours', 'Нужны вы', [task('pay.3', 'Возврат денег', 'yours', 'ждёт вашего ответа', 'hard', { ...money, ...at(0) }), task('find.4', 'Подсказки при вводе', 'yours', 'нет критериев', 'medium')]],
    ['works', 'В работе', [task('pay.5', 'История платежей', 'works', 'идут тесты', 'medium', at(1, true)), task('pay.4', 'Письмо с чеком', 'works', 'пишет тест без почты', 'medium', at(0))]],
    ['own', 'Делаете вы', [task('49', 'Запись DNS для писем', 'own', 'код пишете вы', 'simple')]],
    ['ready', 'Можно начать', [
      task('pay.6', 'Повтор платежа', 'ready', 'ждёт свободного места', 'simple', money),
      task('find.1', 'Индекс товаров', 'ready', '', 'medium', stop),
      task('find.2', 'Строка поиска в шапке', 'ready', '', 'simple'),
      task('41', 'Сбой при нулевой сумме', 'ready', 'срочный баг', 'medium', { ...money, bug: true }),
      task('52', 'Сжать картинки каталога', 'ready', '', 'simple'),
      task('53', 'Ленивая загрузка картинок', 'ready', '', 'simple'),
      task('47', 'Обновить Laravel до 13', 'ready', '', 'hard', stop),
    ]],
    ['waits', 'Ждут других', [
      task('pay.7', 'Отчёт бухгалтеру', 'waits', 'после задачи 5', 'medium', stop),
      task('find.3', 'Фильтр по цене и цвету', 'waits', 'после задачи 1', 'medium'),
      task('find.5', 'Страница результатов', 'waits', 'после задач 1 и 2', 'hard'),
      task('find.6', 'Поиск с опечатками', 'waits', 'после задачи 1', 'medium'),
      task('48', 'Убрать старую корзину', 'waits', 'после задачи 47', 'medium'),
    ]],
    ['later', 'Отложены', ['Тёмная тема', 'Отзывы', 'Сравнение товаров'].map((title, i) => task(`${60 + i}`, title, 'later', '', null))],
  ]
  const main = timed(screen(track('you'), {}), busy)
  return {
    ...main,
    view: {
      ...main.view,
      sections: sections.map(([mark, name, rows]) => ({ mark, name, count: rows.length, rows })),
      done: ['Подключить банк', 'Форма оплаты', 'Каталог'].map((title, i) => task(`${i + 1}`, title, 'done', 'готово', null)),
    },
    first: 'shop-41',
    tasks: ['shop-52', 'shop-53', 'shop-41'],
  }
}

/** Тот же макет с задачей 3 в другом положении. */
function screen(steps: Step[], change: Partial<Card>): Screen {
  const shown = { ...card, ...change }
  const at = <T extends Row>(row: T): T => (row.id === shown.id ? { ...row, mark: shown.mark, words: shown.words, steps } : row)
  // Окно само открывает первую ждущую задачу: ею и должна быть показываемая.
  const own = { id: shown.id, title: shown.title, mark: 'yours' as const, words: view.now.find((n) => n.id === shown.id && n.mark === 'yours')?.words ?? shown.words, program: shown.program, time: shown.time_here!, session: view.now.find((n) => n.id === shown.id)?.session ?? null }
  const now = shown.mark === 'yours' ? [own, ...view.now.filter((n) => n.id !== shown.id && n.mark !== 'yours')] : view.now
  return {
    view: { ...view, now, queue: view.queue.map(at), sections: view.sections.map((s) => ({ ...s, rows: s.rows.map(at) })) },
    cards: { [shown.id]: shown },
  }
}

/** У доски сверх общего макета есть прогноз и время вопроса. */
function kanban(): Screen {
  const base = screen(track('you'), {})
  const words: Record<string, string> = { [receipt.id]: 'пишет тест без почты' }
  const times: Record<string, number> = { [receipt.id]: 660, [history.id]: 120 }
  return {
    ...base,
    view: {
      ...base.view,
      queue: base.view.queue.map((r) => {
        const spent = times[r.id]
        const steps = spent ? r.steps.map((s, i) => (i === r.step ? { ...s, time: { secs: spent, since: null } } : s)) : r.steps
        return { ...r, words: words[r.id] ?? r.words, steps }
      }),
      ...busy,
    },
  }
}

// «Список»: те же задачи по номерам, со временем влитых, вопросом и остановками перед слиянием.
const at = (time: string) => `2026-12-24T${time}:00+05:00`
const merged = (r: Row, to: string, took: number): Row => ({
  ...r,
  words: 'сделана',
  steps: r.steps.map((s, i) => (i < 4 ? { ...s, to: i === 3 ? at(to) : null, time: { secs: i ? 0 : took * 60, since: null } } : s)),
})
const stops = (r: Row, over: Partial<Row> = {}): Row => ({ ...r, stops: ['merge'], defer: true, ...over })
const list: View = {
  ...view,
  now: view.now.map((t) => ({ ...t, time: { secs: t.id === receipt.id ? 720 : t.id === history.id ? 180 : t.time.secs, since: null } })),
  queue: [
    merged(paid[0]!, '13:14', 14),
    merged(paid[1]!, '13:47', 31),
    stops(refund, { session: 'ab12', asks: true, defer: false, steps: track('you') }),
    { ...receipt, words: 'пишет тест без почты', session: 'cd34' },
    { ...history, session: 'ef56' },
    stops(retry),
    stops(report, { words: 'после задачи 5' }),
  ],
  ...busy,
}

const timed = (shown: Screen, line: typeof busy): Screen => ({ ...shown, view: { ...shown.view, ...line } })

const now = (r: Row, words: string, secs: number): View['now'][number] => ({
  id: r.id, title: r.title, mark: r.mark === 'yours' ? 'yours' : 'works', words, program: r.program, time: { secs, since: null }, session: r.session,
})
const from = (next: View['next'], times: string[]) => next.map((n, i) => ({ ...n, start: ahead(times[i]!) }))

/** Задача `shop-pay.3` ответ получила и ждёт места: человек не нужен, «Звать меня» — «в беде». */
function calm(): Screen {
  const waits: Row = { ...list.queue[2]!, mark: 'waits', words: 'ждёт свободного места', program: true, stops: [], asks: false, steps: track('now') }
  const queue = list.queue.map((r) => (r.id === waits.id ? waits : { ...r, stops: [] }))
  const [, , , writes, tests] = queue
  const shown: Card = {
    ...card,
    mark: 'waits',
    program: true,
    words: waits.words,
    ask: null,
    stop: false,
    mode: 'auto',
    own: false,
    model: 'opus',
    tokens: { spent: 4_200_000, cap: 20_000_000 },
    events: [{ at: at('14:21'), text: 'Задача 3 решила сама: после проверки', by: 'agent' }, ...card.events],
  }
  return {
    view: {
      ...list,
      ...quiet,
      accept: true,
      road: { ...list.road, stops: ['live'] },
      progress: { title: 'Оплата картой', parts: [2, 0, 0, 2, 3] },
      // Ждущую свободного места программа в «Сейчас» не ставит: открыта она по `first`.
      now: [now(writes!, 'пишет код', 180), now(tests!, 'идут тесты', 120)],
      queue,
      sections: [
        { mark: 'works', name: 'Идут', count: 2, rows: [writes!, tests!] },
        { mark: 'waits', name: 'Ждут других', count: 3, rows: [waits, queue[5]!, queue[6]!] },
      ],
      next: from(view.next, ['16:13', '17:51', '18:31']),
    },
    cards: { [shown.id]: shown },
    start: 'list',
    first: shown.id,
  }
}

/** 14:30: проверка задачи 4 не прошла три раза, 3 и 6 пишут код, 5 влита. */
function stopped(): Screen {
  const check: Row = { ...receipt, mark: 'yours', words: 'три попытки не помогли', program: true, step: 1, steps: track('you', 'check') }
  const writes: Row = { ...refund, mark: 'works', words: 'переносит возврат за проверку', asks: false, session: 'ab12', steps: path(0, 'works') }
  const again: Row = { ...retry, mark: 'works', words: 'пишет ключ повтора', step: 0, session: 'gh78', steps: path(0, 'works') }
  const queue = [...list.queue.slice(0, 2), writes, check, merged({ ...history, mark: 'done', program: false, step: 4, session: null, steps: path(4, 'done') }, '14:24', 29), again, { ...report, words: 'после задачи 4' }]
  const shown: Card = {
    ...card,
    id: check.id,
    number: check.number,
    title: check.title,
    complexity: 'medium',
    risky: false,
    program: true,
    words: 'не проходит проверку',
    step: 1,
    time_here: { secs: 180, since: null },
    stop: false,
    mode: 'auto',
    own: false,
    session: 'cd34',
    report: 'Письмо отправляется, осталась задержка при недоступной почте.',
    changes: { branch: 'shop-pay.4', files: [{ path: 'app/Mail/Receipt.php', added: 82, removed: 0 }] },
    ask: {
      kind: 'check',
      retry: true,
      since: at('14:27'),
      title: 'Тест «почта недоступна» не проходит. Как быть?',
      details: 'Агент чинил три раза: письмо всё равно уходит сразу, а не через 5 минут.',
      options: [],
      answers: true,
      stronger: { model: 'opus', tokens: 2_000_000 },
      criterion: 'Повтора не будет, если почта лежит',
      auto: false,
    },
    events: [{ at: at('14:27'), text: 'Задача 4 не прошла проверку', by: 'program' }, ...card.events],
  }
  return {
    view: {
      ...view,
      ...busy,
      asked: [...busy.asked.map((a) => ({ ...a, to: at('14:21') })), { task: check.id, from: at('14:27'), to: null }],
      forecast: { ...busy.forecast!, end: ahead('16:32') },
      progress: { title: 'Оплата картой', parts: [3, 0, 1, 2, 1] },
      now: [now(check, 'проверка упала', 180), now(writes, 'пишет код', 120), now(again, 'пишет код', 300)],
      queue,
      sections: [
        { mark: 'yours', name: 'Ждут вас', count: 1, rows: [check] },
        { mark: 'works', name: 'Идут', count: 2, rows: [writes, again] },
        { mark: 'waits', name: 'Ждут других', count: 1, rows: [queue[6]!] },
      ],
      five_hours: { used: 43, resets: at('16:40') },
      next: from(view.next, ['16:32', '18:10', '18:50']),
    },
    cards: { [shown.id]: shown },
    start: 'board',
  }
}

/** Лимит «5 часов» кончился на задаче 4: она открыта и ждёт до 16:40. */
function limit(): Screen {
  const words: Record<string, string> = { [receipt.id]: 'лимит, пауза до 16:40', [retry.id]: 'начнётся после 16:40' }
  const queue = list.queue.map((r) => ({ ...r, words: words[r.id] ?? r.words, paused: r.id === receipt.id ? at('16:40') : null }))
  const [, , asks, paused, tests] = queue
  const shown: Card = {
    ...card,
    id: receipt.id,
    number: receipt.number,
    title: receipt.title,
    mark: 'works',
    complexity: 'medium',
    risky: false,
    words: paused!.words,
    time_here: null,
    ask: null,
    stop: false,
    mode: 'auto',
    own: false,
    session: 'cd34',
    model: 'sonnet',
    planned: { model: 'sonnet', effort: 'medium' },
    tokens: { spent: 1_200_000, cap: 20_000_000 },
    report: null,
    changes: { branch: 'shop-pay.4', files: [{ path: 'app/Mail/Receipt.php', added: 82, removed: 0 }] },
    events: [{ at: at('14:19'), text: 'Задача 4 на паузе до 16:40: кончился лимит', by: 'program' }, ...card.events],
  }
  return {
    view: {
      ...list,
      ...limited,
      now: [now(asks!, 'спрашивает', 840), now(paused!, 'пауза до 16:40', 0), now(tests!, 'идут тесты', 180)],
      queue,
      five_hours: { used: 100, resets: at('16:40') },
      next: from(view.next, ['18:49', '20:27', '21:07']),
    },
    cards: { [shown.id]: shown, [card.id]: card },
    start: 'list',
    first: shown.id,
  }
}

/** Сессии макета: у задачи 3 вопрос, задача 4 пишет тест. */
const SESSIONS = { asks: 'd85dcc7a', writes: '7c41e09b' }

function asks(): Screen {
  return { view: list, cards: { [card.id]: { ...card, session: SESSIONS.asks } }, start: 'list', first: card.id, session: 'split' }
}

function writes(): Screen {
  const base = limit()
  const row = list.queue.find((r) => r.id === receipt.id)!
  const shown: Card = { ...base.cards[receipt.id]!, words: row.words, session: SESSIONS.writes, time_here: { secs: 720, since: null }, tokens: { spent: 1_400_000, cap: 20_000_000 } }
  return { view: list, cards: { [shown.id]: shown }, start: 'list', first: shown.id }
}

// Окно задачи поверх списка: те же данные, что в очереди с идущей задачей.
function task(): Screen {
  const base = writes()
  const own = base.cards[receipt.id]!
  const did = (time: string, text: string) => ({ at: `2026-12-24T${time}:00+05:00`, text })
  const shown: Card = {
    ...own,
    criteria: ['Письмо уходит, когда платёж записан', 'В письме номер, сумма и ссылка на заказ', 'Почта недоступна: повтор через 5 минут'],
    doing: [
      did('14:20', 'Пишет тест: почта недоступна'),
      did('14:17', 'Записал Receipt.php, 15 строк'),
      did('14:14', 'Поставил письмо в очередь после записи платежа'),
      did('14:11', 'Прочитал 6 файлов: Order, Payment, шаблоны писем'),
    ],
    planned: { model: 'sonnet', effort: 'medium' },
    changes: { branch: 'shop-pay.4', files: [{ path: 'app/Mail/Receipt.php', added: 82, removed: 0 }] },
    events: [{ at: '2026-12-24T14:09:00+05:00', text: 'Началась: sonnet', by: 'agent' }],
  }
  const cards = { [card.id]: card, [shown.id]: shown }
  return { ...base, first: card.id, cards, popped: receipt.id, task: true }
}

// Остановка перед слиянием: разница задачи 6 и эпика целиком.
const file = (path: string, added: number, removed: number, more: Partial<ReviewFile> = {}): ReviewFile => ({ path, kind: 'changed', added, removed, place: null, read: false, key: path, ...more })
const place = (why: string, lines: string): ReviewFile['place'] => ({ rule: 'advised', why, lines })
const PAYMENT = `final class RetryPayment implements ShouldQueue
{
    public array $backoff = [60, 600, 3600];
    public int $tries = 3;

    public function __construct(private int $orderId) {}

    public function handle(Bank $bank): void
    {
        $order = Order::findOrFail($this->orderId);

        if ($order->isPaid()) {
            return;
        }

        // один ключ на заказ: банк не спишет деньги дважды
        $bank->charge($order, idempotencyKey: "order-{$order->id}");
    }

    public function failed(): void
    {
        Mail::to($this->order()->email)->queue(new PaymentFailed($this->orderId));
    }
}`
const added = (text: string): DiffLine[] => text.split('\n').map((text, i) => ({ old: null, new: i + 1, sign: '+', text }))

function held(): Screen {
  const base = screen(track('you'), {})
  const row = { ...retry, mark: 'yours' as const, words: 'готова, ждёт вас перед слиянием' }
  const shown: Card = {
    ...card,
    id: retry.id,
    number: retry.number,
    complexity: 'simple',
    title: retry.title,
    words: row.words,
    ask: { ...card.ask!, kind: 'held', title: 'Всё проверено. Влить?', details: '', options: [], answers: false },
  }
  const path = 'app/Jobs/RetryPayment.php'
  return {
    view: { ...base.view, now: [now(row, row.words, 780), ...base.view.now.slice(1)] },
    cards: { [shown.id]: shown },
    first: shown.id,
    reading: true,
    review: { tip: 'demo', editor: 'PhpStorm', files: [file(path, 24, 0, { kind: 'new', place: place('один ключ на заказ, второго списания нет', '1–24') }), file('app/Exceptions/PaymentDeclined.php', 1, 1)] },
    lines: { [path]: added(PAYMENT) },
  }
}

function land(): Screen {
  const base = screen(track('you'), {})
  return {
    view: { ...base.view, now: [], land: { id: 'shop-pay', title: 'Оплата картой', base: 'develop', rule: 'ask', since: at('14:08'), why: null } },
    cards: {},
    first: 'shop-pay',
    review: {
      tip: 'demo',
      editor: 'PhpStorm',
      files: [
        file('app/Services/Refund.php', 46, 2, { place: place('больше оплаченного не вернуть', '12–18'), read: true }),
        file('app/Jobs/RetryPayment.php', 24, 0, { place: place('один ключ на заказ, второго списания нет', '15–29'), read: true }),
        file('database/migrations/add_payout_report.php', 13, 0, { place: place('только новая таблица, старые не тронуты', '10–22'), read: true }),
      ],
    },
  }
}

/** Экраны макета; имя — как у образца в `shots/`. */
/** «Звать меня: всегда»: задача 6 показывает план, кода ещё нет. */
function planned(): Screen {
  const stepped = (r: Row, over: Partial<Row> = {}): Row => ({ ...r, mode: 'step', stops: ['code', 'merge'], ...over })
  const held = (r: Row, words: string): Row => stepped(r, { mark: 'yours', words, step: 3, steps: path(3, 'yours'), stops: ['merge'] })
  const [first, second] = list.queue
  const shows = stepped(retry, { mark: 'yours', words: 'план готов, ждёт вас', step: 0, steps: path(0, 'yours'), risky: true })
  const queue = [first!, second!, stepped(refund, { words: 'идёт приёмка', mark: 'works', program: true, step: 2, steps: path(2, 'works'), asks: false, stops: ['merge'] }),
    held(receipt, 'прочитайте и влейте'), held(history, 'прочитайте и влейте'), shows, stepped(report, { words: 'после задачи 5' })]
  const shown: Card = {
    ...card,
    id: shows.id,
    number: shows.number,
    title: shows.title,
    complexity: 'simple',
    words: 'показывает план',
    time_here: { secs: 420, since: null },
    ask: {
      kind: 'plan',
      retry: true,
      since: at('14:31'),
      title: 'показывает план, кода ещё нет',
      details: '1. Три повтора: через 1, 10 и 60 минут\n2. После третьего покупатель получает письмо\n3. Один ключ на заказ: дважды деньги не спишутся',
      options: [],
      answers: true,
      stronger: null,
      criterion: null,
      auto: null,
    },
    started: true,
    stop: true,
    mode: 'step',
    own: false,
    report: null,
    changes: null,
  }
  return {
    view: { ...list, always: true, queue, now: [now(shows, 'показывает план', 420), now(queue[3]!, 'ждёт слияния', 600)], sections: [] },
    cards: { [shows.id]: shown },
    start: 'list',
  }
}

/** «Делаю сам»: код задачи 6 пишет человек. */
function mine(): Screen {
  const base = kanban()
  const yours: Row = {
    ...retry,
    mark: 'yours',
    words: 'пишете вы, проверит программа',
    mode: 'mine',
    own: true,
    step: 0,
    steps: track('you'),
    mine: { since: at('14:06'), folder: '.claude/worktrees/shop-pay-6', passed: false, tail: 'FAIL RetryPaymentTest: письмо после третьей попытки не ушло', flaw: null },
  }
  const shown: Card = {
    ...card,
    id: yours.id,
    number: yours.number,
    title: yours.title,
    complexity: 'simple',
    words: yours.words,
    time_here: { secs: 900, since: null },
    ask: null,
    stop: false,
    mode: 'mine',
    own: true,
    session: null,
    report: null,
    changes: null,
  }
  return {
    ...base,
    start: 'board',
    view: { ...base.view, queue: base.view.queue.map((r) => (r.id === yours.id ? yours : r.id === refund.id ? { ...r, mark: 'works', asks: false } : r)), now: [now(yours, 'пишете вы', 900), ...base.view.now.filter((n) => n.id !== refund.id)] },
    cards: { [yours.id]: shown },
  }
}

export const screens: Record<string, Screen> = {
  Steps: planned(),
  Mine: mine(),
  Start: starting(timed(screen(track('you'), {}), busy)),
  Read: held(),
  Land: land(),
  Kanban: { ...kanban(), start: 'board' },
  Main: timed(screen(track('you'), {}), busy),
  Compact: { ...timed(screen(track('you'), {}), busy), hidden: true },
  Calm: calm(),
  Stopped: stopped(),
  Tasks: tasks(),
  TasksKanban: {
    ...tasks(),
    tasks: undefined,
    kanban: true,
    fixes: [
      { fix: 'criteria', id: 'shop-find.4' },
      { fix: 'merge', keep: 'shop-52', other: 'shop-53', path: 'resources/js/images.js' },
      { fix: 'path', id: 'shop-find.5', from: 'resources/views/Search.blade.php', to: 'resources/js/pages/Search.vue' },
    ],
  },
  Line: { view: list, cards: { [card.id]: card }, start: 'list' },
  Limit: limit(),
  SessionAsk: asks(),
  SessionFull: { ...writes(), session: 'full', bare: true },
  SessionWin: { ...writes(), popped: receipt.id },
  Task: task(),
  NewTask: {
    ...timed(screen(track('you'), {}), busy),
    create: {
      kind: 'task',
      title: 'Корзина одна на всех устройствах',
      details: 'Покупатель вошёл с телефона и видит корзину, которую собрал на компьютере.',
      form: { log: null, epics: [] },
      soon: [ahead('16:26'), ahead('16:44')],
    },
  },
  NewHot: {
    ...timed(screen(track('you'), {}), busy),
    create: {
      kind: 'bug',
      title: 'Заказ не оформляется, если скидка на товар 100%',
      urgent: true,
      form: { log: { path: '/work/shop/storage/logs/laravel.log', name: 'laravel.log', error: 'DivisionByZeroError в Checkout.php, строка 88', at: at('14:02') }, epics: [] },
      soon: [ahead('14:21'), ahead('14:48')],
    },
  },
}
