import { createApp } from 'vue'
import { core } from './core'
import { templates } from './templates'

createApp(templates.default, { core }).mount('#app')
