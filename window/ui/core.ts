/** Всё, что страница умеет просить у программы. О Tauri знает только этот файл. */
import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'

export interface Project {
  path: string
  running: boolean
  /** Его смотрели в прошлый раз. */
  chosen: boolean
}

/** Снимок очереди: поля — как в `src/view.rs`, здесь только те, что страница показывает. */
/** Эпик или группа — `Target` в `src/forest.rs`. */
export type Target = { epic: string } | { group: string }

/** Назначенный запуск — `Plan` в `src/board.rs`; `at: null` — следом за идущей очередью. */
export interface Plan {
  target: Target
  at: string | null
  parallel: number
  accept: boolean
  always: boolean
}

/** Что покажет экран «Начать» — `Start` в `src/view/start.rs`. */
export interface Start {
  view: View
  variants: { parallel: number; accept: boolean; always: boolean; forecast: Forecast | null }[]
  after: string | null
  unclear: string[]
  led: boolean
  plan: Plan | null
  command: string | null
  parallel: number
  accept: boolean
  always: boolean
}

export interface View {
  /** Очередь на доске ждёт своего часа. */
  begins?: Plan | null
  planned?: Plan | null
  project: string
  /** Меняется вместе с задачами: по нему их проверяют заново. */
  edited: number
  running: boolean
  paused: boolean
  /** Команда, что продолжит очередь, которую никто не ведёт. */
  resume: string | null
  /** Очередь принимает убранные тесты и рискованные места сама — «в беде». */
  accept: boolean
  /** «Звать меня: всегда»: каждая задача покажет план и встанет перед слиянием. */
  always: boolean
  road: Road
  /** Что уже в основной ветке и ждёт выпуска: эпики по одному, баги одной строкой. */
  unreleased: { epic: string | null; bugs: number; since: string }[]
  /** Номер, что у покупателей, и следующий; `null` — выпусков нет или ещё не было. */
  version: { current: string; next: string | null } | null
  /** Эпик или группа, что ждут «Влить». */
  land: Land | null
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
  /** Закрытые задачи, свежие первыми. */
  done: Row[]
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
  stop: 'answer' | 'start' | 'plan' | 'criteria' | 'own' | 'check' | 'accept' | 'read' | 'land'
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

export type Mode = 'auto' | 'stop' | 'step' | 'mine'

export interface Row {
  /** Подпись строки — предупреждение; ставит только экран «Начать». */
  warn?: boolean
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
  bug: boolean
  /** Помечена «с остановкой». */
  stop: boolean
  /** Режим, по которому задача идёт; `own` — его выбрали у неё самой. */
  mode: Mode
  own: boolean
  /** Эпик, в котором задача лежит. */
  epic: { id: string; title: string } | null
  groups: string[]
  /** Дальше — тоже только у строк очереди. Живая сессия задачи. */
  session: string | null
  /** Остановленная, которую можно вернуть: с какого времени она стоит. */
  retry: string | null
  defer: boolean
  /** Перед какими своими шагами задача ждёт человека. */
  stops: Step['name'][]
  /** Ждущая спрашивает, а не стоит с бедой. */
  asks: boolean
  /** Стоит на остановке: к какому шагу её пустит слово человека. */
  held?: Before | null
  /** Ждёт лимита или сервера: до этого времени. */
  paused: string | null
  /** «Делаю сам»: код пишет человек. Без `folder` копия ещё готовится; `passed` — прошло ли сохранённое проверку проекта. */
  mine: { since: string; folder: string | null; passed: boolean | null; tail: string; flaw: string | null } | null
  /** Задачу можно взять себе. */
  take: boolean
}

export interface Card {
  /** Только у страницы: карточку программа ещё не прислала, есть лишь строка снимка. */
  pending?: true
  /** Виденная раньше, пока не пришла свежая: вопрос мог смениться, по ней не отвечают. */
  cached?: true
  id: string
  number: string
  title: string
  mark: Mark
  program: boolean
  complexity: 'simple' | 'medium' | 'hard' | null
  risky: boolean
  /** Номера открытых задач, после которых эта может начаться, и тех, что ждут её. */
  after: string[]
  before: string[]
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
  mode: Mode
  own: boolean
  tokens: { spent: number; cap: number } | null
  /** Что сессия сказала напоследок. */
  report: string | null
  changes: Changes | null
  time: Clock | null
  events: { at: string; text: string; by: 'agent' | 'program' | 'you' }[]
  /** Когда задача готова: по пункту. */
  criteria: string[]
  /** Последние действия агента из журнала сессии, новые сверху. */
  doing: { at: string; text: string }[]
}

export interface Changes {
  branch: string
  files: { path: string; added: number; removed: number }[]
}

export type Before = 'check' | 'accept' | 'merge'

export interface Ask {
  /** `held` — ждёт разрешения пойти к шагу `before`; `check` — не прошла проверку; `plan` — показывает план, кода нет. */
  kind: 'question' | 'dialog' | 'held' | 'check' | 'consent' | 'plan' | 'other'
  before?: Before | null
  /** Задачу можно вернуть без ответа словами. */
  retry: boolean
  /** Когда задан вопрос: тот же заголовок в другое время — новый вопрос. */
  since: string | null
  title: string
  details: string
  options: string[]
  /** Очередь примет ответ словами. */
  answers: boolean
  /** Отдать модели сильнее; `null` — пункта нет. */
  stronger: { model: string; tokens: number | null } | null
  /** Критерий, который можно убрать: задача не проходит по нему одному. */
  criterion: string | null
  /** Настройка «впредь сразу сильнее»; `null` — задача не стоит на проверке. */
  auto: boolean | null
}

/** Эпик или группа проверены и ждут «Влить» — `Land` в `src/view.rs`. */
export interface Land {
  id: string
  title: string
  base: string
  rule: 'ask' | 'risky'
  since: string | null
  /** Почему после «Влить» остановились снова; `null` — всё проверено. */
  why: string | null
}

/** Разница перед слиянием — `src/diff.rs`. */
export interface Review {
  /** Сначала те, что читать самому. */
  files: ReviewFile[]
  tip: string
  editor: string | null
}

export interface ReviewFile {
  path: string
  kind: 'changed' | 'new' | 'deleted' | 'binary'
  added: number
  removed: number
  /** Почему читать самому; `why` — словами ревью. */
  place: { rule: 'advised' | 'risky' | 'high'; why: string | null; lines: string | null } | null
  read: boolean
  key: string
}

export interface DiffLine {
  old: number | null
  new: number | null
  /** `@` — начало куска. */
  sign: '@' | '+' | '-' | ' '
  /** Код из файлов: только текстом, не разметкой. */
  text: string
}

/** Что изменило «Больше не останавливать здесь». */
export type Dropped = { rule: 'label' } | { rule: 'call' } | { rule: 'land'; project: boolean; person: boolean }

/** Поручения очереди — `Act` в `desk/src/act.rs`. */
export type Demand =
  | { do: 'start'; target: Target; at: string | null; parallel: number; accept: boolean; always: boolean }
  | { do: 'unstart'; target: Target }
  | { do: 'pause' }
  | { do: 'resume' }
  | { do: 'call'; accept: boolean; always: boolean }
  | { do: 'answer'; issue: string; text: string }
  | { do: 'chain'; on: boolean }
  | { do: 'new'; title: string }
  | { do: 'retry'; issue: string; since: string }
  | { do: 'read'; key: string }
  | { do: 'land'; issue: string; tip: string; since: string | null }
  | { do: 'return'; issue: string; tip: string; text: string }
  | { do: 'stronger'; issue: string; since: string }
  | { do: 'unmet'; issue: string; since: string; what: string }
  | { do: 'auto'; on: boolean }
  | { do: 'mode'; issues: string[]; mode: Mode | 'rule' }
  | { do: 'submit'; issue: string }
  | { do: 'folder'; issue: string }
  | { do: 'model'; issue: string; model: string; effort: string }
  | { do: 'order'; issues: string[] }
  | { do: 'defer'; issues: string[] }
  | { do: 'criteria'; issue: string; criteria: string[] }
  | { do: 'path'; issue: string; from: string }
  | { do: 'first'; issues: string[] }
  | { do: 'group'; issues: string[]; name: string }
  | { do: 'merge'; issues: string[] }

/** Почему программа отказала — `Refusal` в `desk/src/act.rs`. */
export type Refusal =
  | { why: 'no_home' | 'no_board' | 'no_queue' | 'already_stopped' | 'empty_answer' | 'empty_title' | 'no_clipboard' | 'denied' | 'project_calls' | 'no_review' | 'project_forbids' | 'no_editor' | 'no_file' }
  | { why: 'not_led'; command: string }
  | { why: 'foreign_task' | 'not_asked' | 'awaits_land' | 'runs' | 'already_told' | 'held' | 'changed' | 'started' | 'unread' | 'coded'; issue: string }
  | { why: 'not_session' | 'foreign_session'; session: string }
  | { why: 'unsent' }
  | { why: 'not_taken'; reason: string }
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

/** Что показывает отдельное окно — `Popped` в `src/popout.rs`. */
export interface Popped {
  path: string
  issue: string
  /** Окно самой задачи, а не её сессии. */
  task?: boolean
  /** Откуда на экране окно задачи растёт: левый верхний угол и размеры. */
  from?: [number, number, number, number]
}

export type Level = 'simple' | 'medium' | 'hard'

/** Что помешает очереди — `Fix` в `src/check.rs`. */
export type Fix =
  | { fix: 'criteria'; id: string }
  | { fix: 'merge'; keep: string; other: string; path: string }
  | { fix: 'path'; id: string; from: string; to: string | null }

/** Набранное в форме новой задачи — `Draft` в `src/compose.rs`. */
export interface Draft {
  bug: boolean
  title: string
  details: string
  criteria: string[]
  files: string[]
  /** `null` — оценит оценщик очереди. */
  complexity: Level | null
  risky: boolean
  stop: boolean
  urgent: boolean
  epic: string | null
  shot: string | null
  log: string | null
}

export interface NewForm {
  log: { path: string; name: string; error: string; at: string } | null
  epics: { id: string; title: string }[]
}

export interface Check {
  alike: { id: string; title: string; done: boolean } | null
  /** Начнётся и будет готова; `null` — прогноза нет. */
  soon: [Moment, Moment] | null
}

export interface Proposal {
  criteria: string[]
  files: string[]
  complexity: Level
  risky: boolean
}

/** Часть большой работы — будущая задача; `after` — номера частей, без которых её не начать. */
export interface Part {
  title: string
  what: string
  criteria: string[]
  complexity: Level
  risky: boolean
  after: number[]
}

/** Кнопки «Записать в очередь», «Просто записать» и «Отложить». */
export type Keep = 'queue' | 'aside' | 'later'

/** Форма новой задачи — команды `new_*` в `src/main.rs`. */
export interface Composer {
  form(path: string): Promise<NewForm>
  check(draft: Draft): Promise<Check>
  propose(path: string, draft: Draft): Promise<Proposal>
  slice(path: string, draft: Draft): Promise<Part[]>
  /** Без частей — одна задача, с частями — эпик из них. */
  write(path: string, draft: Draft, parts: Part[], keep: Keep): Promise<string>
  /** Снимок из буфера обмена файлом. */
  picture(path: string): Promise<string>
  /** Файлы, что перетащили в окно; вернувшееся отписывает. */
  dropped(on: (paths: string[]) => void): Promise<() => void>
}

export interface Core {
  start(path: string, target: Target, at: string | null): Promise<Start>
  compose: Composer
  /** От него зависит рамка окна: на Mac кнопки рисует система, на Windows — страница. */
  system: 'mac' | 'windows' | 'other'
  window(what: 'minimize' | 'maximize' | 'close'): Promise<void>
  projects(): Promise<Project[]>
  /** Снимки проекта приходят, пока не попросят следить за другим. */
  watch(path: string, on: (view: View) => void): Promise<void>
  /** Следующие снимки — с карточкой этой задачи. */
  look(id: string): Promise<void>
  /** Что помешает очереди: считается по просьбе, не со снимком. */
  fixes(path: string): Promise<Fix[]>
  /** Критерии от дешёвой модели; записывает их только `criteria`. */
  propose(path: string, issue: string): Promise<string[]>
  act(path: string, what: Demand): Promise<void>
  review(path: string, issue: string): Promise<Review>
  diffLines(path: string, issue: string, file: string): Promise<{ lines: DiffLine[]; cut: boolean }>
  openFile(path: string, issue: string, file: string, line: number): Promise<void>
  neverHere(path: string, issue: string): Promise<Dropped>
  /** В буфер: команда сессии, а без неё — продолжить очередь. */
  copy(path: string, session: string | null): Promise<void>
  /** Кадры идут, пока окно видно и страница успевает их рисовать. */
  terminal(path: string, session: string, size: { rows: number; cols: number }, on: (frame: Frame) => void): Promise<Terminal>
  /** Строка работающей сессии задачи: вставить и нажать Enter. */
  say(path: string, session: string, text: string): Promise<void>
  /** Задача или её сессия отдельным окном с этим названием; открытое выходит вперёд. */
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
  start: (path, target, at) => invoke('start', { path, target, at }),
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
  fixes: (path) => invoke('fixes', { path }),
  propose: (path, issue) => invoke('fixes_propose', { path, issue }),
  act: (path, what) => invoke('act', { path, what }),
  review: (path, issue) => invoke('diff_review', { project: path, issue }),
  diffLines: (path, issue, file) => invoke('diff_lines', { project: path, issue, path: file }),
  openFile: (path, issue, file, line) => invoke('open_file', { project: path, issue, path: file, line }),
  neverHere: (path, issue) => invoke('drop_stop', { project: path, issue }),
  copy: (path, session) => invoke('copy', { path, session }),
  say: (path, session, text) => invoke('say', { path, session, text }),
  popout: (what, title) => invoke('popout', { what, title }),
  popin: (what) => invoke('popin', { what }),
  returned: async (on) => void (await listen<Popped>('session-return', (e) => on(e.payload))),
  compose: {
    form: (path) => invoke('new_form', { path }),
    check: (draft) => invoke('new_check', { draft }),
    propose: (path, draft) => invoke('new_propose', { path, draft }),
    slice: (path, draft) => invoke('new_slice', { path, draft }),
    write: (path, draft, parts, keep) => invoke('new_write', { path, draft, parts, keep }),
    picture: (path) => invoke('new_picture', { path }),
    dropped: (on) =>
      getCurrentWebview().onDragDropEvent(({ payload }) => {
        if (payload.type === 'drop') on(payload.paths)
      }),
  },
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
