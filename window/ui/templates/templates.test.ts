import { flushPromises, mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import type { Core } from '../core'
import { templates } from '.'

const evil = '<img src=x onerror=alert(1)>'
const core: Core = { projects: async () => [{ path: evil, running: true }] }

test.each(Object.entries(templates))('шаблон %s показывает чужой текст буквами', async (_, template) => {
  const page = mount(template, { props: { core } })
  await flushPromises()
  expect(page.text()).toContain(evil)
  expect(page.find('img').exists()).toBe(false)
})

test('шаблоны не знают о Tauri и не вставляют разметку из данных', () => {
  const files = import.meta.glob<string>(['./**/*.{vue,ts}', '!./**/*.test.ts'], { query: '?raw', import: 'default', eager: true })
  expect(Object.keys(files)).toContain('./default/App.vue')
  for (const [name, text] of Object.entries(files)) expect(text, name).not.toMatch(/@tauri-apps|invoke|v-html|innerHTML/)
})
