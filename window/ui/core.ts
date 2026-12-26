/** Всё, что страница умеет просить у программы. О Tauri знает только этот файл. */
import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

export interface Project {
  path: string
  running: boolean
  /** Его смотрели в прошлый раз. */
  chosen: boolean
}

/** Снимок очереди: поля — как в `src/view.rs`, здесь только те, что страница показывает. */
export interface View {
  project: string
  running: boolean
  paused: boolean
  /** Команда, что продолжит очередь, которую никто не ведёт. */
  resume: string | null
  /** Очередь принимает убранные тесты и рискованные места сама — «в беде». */
  accept: boolean
  road: Road
  /** Что уже в основной ветке и ждёт выпуска: эпики по одному, баги одной строкой. */
  unreleased: { epic: string | null; bugs: number; since: string }[]
  /** Номер, что у покупателей, и следующий; `null` — выпусков нет или ещё не было. */
  version: { current: string; next: string | null } | null
  /** Задача, которую попросили смотреть. */
  card: Card | null
  reading: boolean
  /** `parts` — задачи очереди: готово, не прошло, ждёт человека, идёт, впереди. */
  progress: { title: string | null; parts: [number, number, number, number, number] } | null
  now: Now[]
  /** Задачи идущего эпика или группы по порядку выполнения. */
  queue: Row[]
  /** Незакрытые задачи по разделам. */
  sections: Section[]
  five_hours: Limit | null
  week: Limit | null
  troubles: string[]
  /** Прошлое мест очереди: отрезки внутри места не пересекаются. */
  places: Segment[][]
  asked: Asked[]
  /** `null` — очередь никто не ведёт или задачи не прочитаны. */
  forecast: Forecast | null
  /** Открытые эпики и группы, что не у этой очереди. */
  next: Next[]
  /** Кончив, очередь сама возьмёт первый из `next`. */
  chain: boolean
}

/** Сколько прошло: `secs` секунд и, если время ещё идёт, всё после `since`. */
export interface Clock {
  secs: number
  since: string | null
}

export function minutes(clock: Clock, now: number): number {
  const running = clock.since === null ? 0 : Math.max(0, now - Date.parse(clock.since)) / 1000
  return Math.floor((clock.secs + running) / 60)
}

/** Момент впереди: не раньше `at` и не раньше, чем через `after` секунд от «сейчас». */
export interface Moment {
  at: string
  after: number
}

/** Когда он наступит, в миллисекундах: опоздавшая задача сдвигает всё, что за ней. */
export function moment(ahead: Moment, now: number): number {
  return Math.max(Date.parse(ahead.at), now + ahead.after * 1000)
}

/** Задача или этап эпика целиком. */
export type What = { task: string } | { stage: 'review' | 'run' | 'merge' }

export interface Ahead {
  kind: 'agent' | 'program'
  what: What
  from: Moment
  to: Moment
  /** Похожих в прошлом не было: срок примерный. */
  rough: boolean
}

/** Когда понадобится человек; сколько он будет отвечать — предположение. */
export interface Need {
  what: What
  stop: 'answer' | 'start' | 'criteria' | 'own' | 'read' | 'land'
  from: Moment
  to: Moment
}

export interface Forecast {
  /** Места — в том же порядке, что в `View.places`. */
  places: Ahead[][]
  person: Need[]
  /** Когда всё окажется в основной ветке; `null` — срока не назвать. */
  end: Moment | null
  rough: boolean
}

export interface Step {
  name: 'code' | 'check' | 'accept' | 'merge' | 'review' | 'run' | 'base' | 'release' | 'live'
  state: 'done' | 'now' | 'you' | 'ahead'
  from: string | null
  to: string | null
  time: Clock
}

/** Ветки проекта на пути; `stops` — перед какими шагами очередь ждёт человека. */
export interface Road {
  epic: boolean
  base: string
  live: string | null
  stops: Step['name'][]
  /** Общая ветка очереди; `null` — задачи вливаются прямо в основную. */
  branch: string | null
}

export interface Segment {
  kind: 'agent' | 'program' | 'limit' | 'sleep'
  task: string | null
  from: string
  /** `null` — ещё идёт. */
  to: string | null
}

export interface Asked {
  /** `null` — ждёт вся работа, а не одна задача. */
  task: string | null
  from: string
  to: string | null
}

export interface Next {
  /** Когда до него дойдёт очередь. */
  start: Moment | null
  epic: boolean
  id: string
  title: string
  left: number
}

export interface Now {
  /** Живая сессия задачи. */
  session: string | null
  id: string
  title: string
  mark: 'works' | 'yours'
  words: string
  program: boolean
  time: Clock
}

export type Mark = 'yours' | 'works' | 'ready' | 'waits' | 'own' | 'later' | 'done'

export interface Section {
  mark: Mark
  name: string
  count: number
  rows: Row[]
}

export interface Row {
  id: string
  number: string
  title: string
  mark: Mark
  words: string
  complexity: 'simple' | 'medium' | 'hard' | null
  depth: number
  program: boolean
  /** Код, проверка, приёмка, слияние — 0–3, сделана — 4. */
  step: number | null
  /** Весь путь задачи очереди; у остальных пуст. */
  steps: Step[]
  /** Номера открытых задач, после которых эта может начаться. */
  waits_for: string[]
  risky: boolean
  /** Дальше — тоже только у строк очереди. Живая сессия задачи. */
  session: string | null
  /** Остановленная, которую можно вернуть: с какого времени она стоит. */
  retry: string | null
  defer: boolean
  /** Перед какими своими шагами задача ждёт человека. */
  stops: Step['name'][]
  /** Ждущая спрашивает, а не стоит с бедой. */
  asks: boolean
  /** Ждёт лимита или сервера: до этого времени. */
  paused: string | null
}

export interface Card {
  id: string
  number: string
  title: string
  mark: Mark
  program: boolean
  complexity: 'simple' | 'medium' | 'hard' | null
  risky: boolean
  words: string
  step: number | null
  time_here: Clock | null
  /** Чего задача ждёт от человека. */
  ask: Ask | null
  /** Ответ на доске, очередь его ещё не прочла. */
  sent: boolean
  session: string | null
  model: string | null
  /** Модель и усилие, с которыми задачу возьмут; `null` — по настройкам сессии. */
  planned: { model: string | null; effort: string | null }
  /** Очередь за задачу уже бралась: модель ей не меняют. */
  started: boolean
  /** «С остановкой»: перед слиянием ждёт человека. */
  stop: boolean
  tokens: { spent: number; cap: number } | null
  /** Что сессия сказала напоследок. */
  report: string | null
  changes: Changes | null
  time: Clock | null
  events: { at: string; text: string; by: 'agent' | 'program' | 'you' }[]
  /** Когда задача готова: по пункту. */
  criteria: string[]
}

export interface Changes {
  branch: string
  files: { path: string; added: number; removed: number }[]
}

export interface Ask {
  /** `held` — всё прошло, ждёт разрешения влить; `check` — не прошла проверку. */
  kind: 'question' | 'dialog' | 'held' | 'check' | 'consent' | 'other'
  /** Задачу можно вернуть без ответа словами. */
  retry: boolean
  /** Когда задан вопрос: тот же заголовок в другое время — новый вопрос. */
  since: string | null
  title: string
  details: string
  options: string[]
  /** Очередь примет ответ словами. */
  answers: boolean
}

/** Поручения очереди — `Act` в `src/act.rs`. */
export type Demand =
  | { do: 'pause' }
  | { do: 'resume' }
  | { do: 'call'; accept: boolean }
  | { do: 'answer'; issue: string; text: string }
  | { do: 'chain'; on: boolean }
  | { do: 'new'; title: string }
  | { do: 'retry'; issue: string; since: string }
  | { do: 'mode'; issue: string; stop: boolean }
  | { do: 'model'; issue: string; model: string; effort: string }
  | { do: 'order'; issues: string[] }
  | { do: 'defer'; issue: string }

/** Почему программа отказала — `Refusal` в `src/act.rs`. */
export type Refusal =
  | { why: 'no_home' | 'no_board' | 'no_queue' | 'already_stopped' | 'empty_answer' | 'empty_title' | 'no_clipboard' | 'project_calls' | 'no_review' }
  | { why: 'not_led'; command: string }
  | { why: 'foreign_task' | 'not_asked' | 'already_told' | 'held' | 'changed' | 'started'; issue: string }
  | { why: 'not_session' | 'foreign_session'; session: string }
  | { why: 'other'; text: string }

export interface Limit {
  used: number
  resets: string
}

export type Paint = 'default' | { index: number } | { rgb: [number, number, number] }

/** Отрезок строки терминала: чего в `look` нет, то обычное. */
export interface Run {
  /** Чужой текст: только текстом, не разметкой. */
  text: string
  look: { fg?: Paint; bg?: Paint; bold?: true; dim?: true; italic?: true; underline?: true; inverse?: true }
  /** Весь текст — один знак на столько столбцов; иначе у каждого знака свой столбец. */
  sign?: number
}

/** Что изменилось на терминале — `Frame` в `src/session.rs`. */
export interface Frame {
  rows: number
  cols: number
  /** Изменившиеся строки с номерами от нуля; сменился размер — прежние строки не в счёт. */
  lines: [number, Run[]][]
  /** Строка и столбец. */
  cursor: [number, number] | null
  /** Программа закончилась, кадров больше не будет. */
  ended: { code: number; last: string | null } | null
}

/** Ввод терминала — `Input` в `src/session.rs`. */
export type Input =
  | { do: 'key'; key: string; shift: boolean; ctrl: boolean; alt: boolean; meta: boolean }
  | { do: 'paste'; text: string }
  /** Щелчки колеса, до 127: больше нуля — к старому. */
  | { do: 'wheel'; steps: number; row: number; col: number }
  | { do: 'resize'; rows: number; cols: number }

/** Открытый терминал сессии; закрытый агента не останавливает. */
export interface Terminal {
  input(what: Input): Promise<void>
  close(): Promise<void>
}

/** Чью сессию показывает отдельное окно — `Popped` в `src/popout.rs`. */
export interface Popped {
  path: string
  issue: string
}

export interface Core {
  /** От него зависит рамка окна: на Mac кнопки рисует система, на Windows — страница. */
  system: 'mac' | 'windows' | 'other'
  window(what: 'minimize' | 'maximize' | 'close'): Promise<void>
  projects(): Promise<Project[]>
  /** Снимки проекта приходят, пока не попросят следить за другим. */
  watch(path: string, on: (view: View) => void): Promise<void>
  /** Следующие снимки — с карточкой этой задачи. */
  look(id: string): Promise<void>
  act(path: string, what: Demand): Promise<void>
  /** В буфер: команда сессии, а без неё — продолжить очередь. */
  copy(path: string, session: string | null): Promise<void>
  /** Кадры идут, пока окно видно и страница успевает их рисовать. */
  terminal(path: string, session: string, size: { rows: number; cols: number }, on: (frame: Frame) => void): Promise<Terminal>
  /** Сессия отдельным окном с этим названием; открытое выходит вперёд. */
  popout(what: Popped, title: string): Promise<void>
  /** Из отдельного окна: вернуть сессию в главное и закрыть это. */
  popin(what: Popped): Promise<void>
  returned(on: (what: Popped) => void): Promise<void>
}

let latest: Channel<View> | undefined

export const core: Core = {
  system: navigator.userAgent.includes('Windows') ? 'windows' : navigator.userAgent.includes('Mac') ? 'mac' : 'other',
  window: (what) => getCurrentWindow()[what === 'maximize' ? 'toggleMaximize' : what](),
  projects: () => invoke('projects'),
  watch: (path, on) => {
    const channel = new Channel<View>()
    latest = channel
    // Снимок прежнего проекта мог быть в пути, когда выбрали другой.
    channel.onmessage = (view) => {
      if (latest === channel) on(view)
    }
    return invoke('watch', { path, channel })
  },
  look: (id) => invoke('look', { id }),
  act: (path, what) => invoke('act', { path, what }),
  copy: (path, session) => invoke('copy', { path, session }),
  popout: (what, title) => invoke('popout', { what, title }),
  popin: (what) => invoke('popin', { what }),
  returned: async (on) => void (await listen<Popped>('session-return', (e) => on(e.payload))),
  terminal: async (path, session, size, on) => {
    const channel = new Channel<Frame>()
    let closed = false
    const opened = new Promise<number>((resolve, reject) => {
      channel.onmessage = (frame) => {
        if (closed) return
        on(frame)
        // Следующий кадр — после нарисованного: спящая страница новых не просит.
        requestAnimationFrame(() => void opened.then((id) => invoke('terminal_drawn', { id })))
      }
      invoke<number>('terminal_open', { path, session, ...size, channel }).then(resolve, reject)
    })
    const id = await opened
    // По одному: программа разбирает вызовы не по порядку, и буквы поменялись бы местами.
    let last: Promise<unknown> = Promise.resolve()
    const next = (run: () => Promise<void>) => {
      const done = last.then(run)
      last = done.catch(() => {})
      return done
    }
    return {
      input: (input) => next(() => invoke('terminal_input', { id, input })),
      close: () => {
        closed = true
        return next(() => invoke('terminal_close', { id }))
      },
    }
  },
}
