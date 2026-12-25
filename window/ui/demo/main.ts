import './freeze'
import { createApp } from 'vue'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'
import { screens } from './shop'

const screen = new URLSearchParams(location.search).get('screen') ?? 'Kanban'
const core = demo(screen)
document.documentElement.lang = ru.locale
createApp(templates.default, { core, words: ru, start: screens[screen]?.start ?? 'scheme' }).mount('#app')
