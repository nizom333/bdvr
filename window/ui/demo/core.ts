/** Программа понарошку: страница открывается без Tauri на данных макета. В сборку окна не попадает. */
import type { Core, View } from '../core'
import { screens } from './shop'

export function demo(name: string): Core {
  const screen = screens[name]
  if (!screen) throw new Error(`экран ${name} не описан в demo/shop.ts`)
  let send: (view: View) => void = () => {}
  return {
    // Макет — окно Mac.
    system: 'mac',
    window: async () => {},
    projects: async () => [{ path: `/work/${screen.view.project}`, running: screen.view.running, chosen: true }],
    watch: async (_, on) => {
      send = on
      on(screen.view)
    },
    look: async (id) => send({ ...screen.view, card: screen.cards[id] ?? null }),
    act: async () => {},
    copy: async () => {},
    terminal: async () => ({ input: async () => {}, close: async () => {} }),
  }
}
