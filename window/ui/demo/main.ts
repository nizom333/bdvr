import './freeze'
import { createApp } from 'vue'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'
import { screens } from './shop'

const screen = new URLSearchParams(location.search).get('screen') ?? 'Kanban'
const core = demo(screen)
document.documentElement.lang = ru.locale
const { start = 'scheme', first, hidden, create, tasks } = screens[screen] ?? {}
localStorage.setItem('inspector', JSON.stringify({ hidden }))
createApp(templates.default, { core, words: ru, start, first, kind: create?.kind, chosen: tasks }).mount('#app')

/** Набранное на образце печатается в саму форму: у программы для этого нет отдельного входа. */
function type() {
  const form = document.querySelector('#app .create')
  if (!form) return requestAnimationFrame(type)
  const put = (selector: string, value: string) => {
    const field = form.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)
    if (!field) return
    field.value = value
    field.dispatchEvent(new Event('input'))
    field.blur()
  }
  put('input', create!.title)
  if (create!.details) put('textarea', create!.details)
  if (create!.urgent) form.querySelector<HTMLElement>(`[role="switch"][aria-label="${ru.create.urgent}"]`)?.click()
}
if (create) type()
