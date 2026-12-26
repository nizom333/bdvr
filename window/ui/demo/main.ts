import './freeze'
import './popped.css'
import { createApp } from 'vue'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'
import { screens } from './shop'

const screen = new URLSearchParams(location.search).get('screen') ?? 'Kanban'
const core = demo(screen)
document.documentElement.lang = ru.locale
const { start = 'scheme', first, hidden, session, popped, task, create, tasks, kanban, starts, reading } = screens[screen] ?? {}
localStorage.setItem('inspector', JSON.stringify({ hidden }))
createApp(templates.default, { core, words: ru, start, first, session, kind: create?.kind, chosen: tasks, cards: kanban, starts }).mount('#app')

// Отдельное окно — та же страница поверх: рамку и кнопки системы рисует этот файл.
if (popped) {
  const frame = document.body.appendChild(document.createElement('div'))
  frame.id = 'popped'
  if (task) frame.className = 'task'
  const path = `/work/${screens[screen]!.view.project}`
  createApp(templates.default, { core: demo(screen), words: ru, popped: { path, issue: popped, task } }).mount(frame.appendChild(document.createElement('div')))
  for (let i = 0; i < 3; i++) frame.appendChild(document.createElement('i'))
}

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

/** Лист изменений открывается той же кнопкой, что и у человека. */
function open() {
  const button = [...document.querySelectorAll<HTMLButtonElement>('#app aside.card button')].find((b) => b.textContent?.trim() === ru.seeChanges)
  if (!button) return requestAnimationFrame(open)
  button.click()
}
if (reading) open()
