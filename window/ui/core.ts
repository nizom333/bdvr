/** Всё, что страница умеет просить у программы. О Tauri знает только этот файл. */
import { Channel, invoke } from '@tauri-apps/api/core'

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
  reading: boolean
  /** `parts` — задачи очереди: готово, не прошло, ждёт человека, идёт, впереди. */
  progress: { title: string | null; parts: [number, number, number, number, number] } | null
  now: Now[]
  five_hours: Limit | null
  week: Limit | null
  troubles: string[]
}

export interface Now {
  id: string
  title: string
  mark: 'works' | 'yours'
  words: string
  program: boolean
  minutes: number
}

export interface Limit {
  used: number
  resets: string
}

export interface Core {
  projects(): Promise<Project[]>
  /** Снимки проекта приходят, пока не попросят следить за другим. */
  watch(path: string, on: (view: View) => void): Promise<void>
}

let latest: Channel<View> | undefined

export const core: Core = {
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
}
