import { createApp } from 'vue'
import { core } from './core'
import { templates } from './templates'
import { words } from './words'

const said = words(navigator.language)
document.documentElement.lang = said.locale
createApp(templates.default, { core, words: said }).mount('#app')
