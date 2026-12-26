/** Программа понарошку: страница открывается без Tauri на данных макета. В сборку окна не попадает. */
import type { Core, View } from '../core'
import { screens } from './shop'
import { tty } from './tty'

export function demo(name: string): Core {
  const screen = screens[name]
  if (!screen) throw new Error(`экран ${name} не описан в demo/shop.ts`)
  let send: (view: View) => void = () => {}
  return {
    // Макет — окно Mac.
    system: 'mac',
    window: async () => {},
    projects: async () => [{ path: `/work/${screen.view.project}`, running: screen.view.running, chosen: true }],
    start: async () => {
      if (!screen.ahead) throw new Error(`экран ${name} не знает, что начинать`)
      return screen.ahead
    },
    watch: async (_, on) => {
      send = on
      on(screen.view)
    },
    look: async (id) => send({ ...screen.view, card: screen.cards[id] ?? null }),
    act: async () => {},
    fixes: async () => screen.fixes ?? [],
    review: async () => screen.review ?? { files: [], tip: '', editor: null },
    diffLines: async (_, __, file) => ({ lines: screen.lines?.[file] ?? [], cut: false }),
    openFile: async () => {},
    neverHere: async () => ({ rule: 'label' }),
    propose: async () => ['подсказки появляются после второй буквы', 'стрелками можно выбрать подсказку'],
    copy: async () => {},
    compose: {
      form: async () => screen.create?.form ?? { log: null, epics: [] },
      check: async () => ({ alike: null, soon: screen.create?.soon ?? null }),
      propose: async () => ({ criteria: [], files: [], complexity: 'medium', risky: false }),
      slice: async () => [],
      write: async () => 'demo',
      picture: async () => '/work/shot.png',
      dropped: async () => () => {},
    },
    terminal: async (_, session, size, on) => {
      const said = tty(session, size.cols)
      on({ rows: said.length, cols: size.cols, lines: said.map((runs, row) => [row, runs]), cursor: null, ended: null })
      return { input: async () => {}, close: async () => {} }
    },
    say: async () => {},
    popout: async () => {},
    popin: async () => {},
    returned: async () => {},
  }
}
