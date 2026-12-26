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
const { start = 'scheme', first, hidden, session, popped } = screens[screen] ?? {}
localStorage.setItem('inspector', JSON.stringify({ hidden }))
createApp(templates.default, { core, words: ru, start, first, session }).mount('#app')

// Отдельное окно — та же страница поверх: рамку и кнопки системы рисует этот файл.
if (popped) {
  const frame = document.body.appendChild(document.createElement('div'))
  frame.id = 'popped'
  const path = `/work/${screens[screen]!.view.project}`
  createApp(templates.default, { core: demo(screen), words: ru, popped: { path, issue: popped } }).mount(frame.appendChild(document.createElement('div')))
  for (let i = 0; i < 3; i++) frame.appendChild(document.createElement('i'))
}
