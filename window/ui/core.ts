/** Всё, что страница умеет просить у программы. О Tauri знает только этот файл. */
import { invoke } from '@tauri-apps/api/core'

export interface Project {
  path: string
  running: boolean
}

export interface Core {
  projects(): Promise<Project[]>
}

export const core: Core = {
  projects: () => invoke('projects'),
}
