import { createApp } from 'vue'
import { templates } from '../templates'
import { ru } from '../words'
import { demo } from './core'

const core = demo(new URLSearchParams(location.search).get('screen') ?? 'Kanban')
document.documentElement.lang = ru.locale
createApp(templates.default, { core, words: ru, start: 'board' }).mount('#app')
