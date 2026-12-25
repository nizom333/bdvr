import './freeze'
import { createApp } from 'vue'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'
import { screens } from './shop'

const screen = new URLSearchParams(location.search).get('screen') ?? 'Kanban'
const core = demo(screen)
document.documentElement.lang = ru.locale
const { start = 'scheme', first, hidden } = screens[screen] ?? {}
localStorage.setItem('inspector', JSON.stringify({ hidden }))
createApp(templates.default, { core, words: ru, start, first }).mount('#app')
