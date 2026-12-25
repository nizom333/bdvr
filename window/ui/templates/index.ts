/** Внешний вид окна. Новый шаблон — папка рядом и строка здесь; получает он только `core` и слова. */
import type { Component } from 'vue'
import Default from './default/App.vue'

export const templates = { default: Default } satisfies Record<string, Component>
