import { createApp } from 'vue'
import { core, type Popped } from './core'
import { templates } from './templates'
import { words } from './words'

const said = words(navigator.language)
document.documentElement.lang = said.locale
// Отдельному окну сессии программа говорит, чью показать, ещё до кода страницы — `src/popout.rs`.
const popped = (window as { __BDVR_SESSION__?: Popped }).__BDVR_SESSION__
createApp(templates.default, { core, words: said, popped }).mount('#app')
