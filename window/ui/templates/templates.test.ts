import { flushPromises, mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import type { Core, View } from '../core'
import { ru } from '../words'
import { templates } from '.'

const evil = '<img src=x onerror=alert(1)>'
const view: View = {
  project: evil,
  running: true,
  reading: false,
  progress: { title: evil, parts: [2, 0, 1, 1, 3] },
  now: [{ id: 'a', title: evil, mark: 'yours', words: evil, program: false, minutes: 14 }],
  five_hours: { used: 42, resets: '2026-12-25T11:40:00Z' },
  week: null,
  troubles: [evil],
}
const core: Core = {
  projects: async () => [{ path: `/work/${evil}`, running: true, chosen: true }],
  watch: async (_, on) => on(view),
}

const open = async (template: (typeof templates)[keyof typeof templates], program: Core) => {
  const page = mount(template, { props: { core: program, words: ru } })
  await flushPromises()
  return page
}

test.each(Object.entries(templates))('шаблон %s показывает чужой текст буквами', async (_, template) => {
  const page = await open(template, core)
  expect(page.text()).toContain(evil)
  expect(page.text()).toContain('сделано 2 из 7')
  expect(page.find('img').exists()).toBe(false)
})

test.each(Object.entries(templates))('шаблон %s без проектов называет команду', async (_, template) => {
  const page = await open(template, { ...core, projects: async () => [] })
  expect(page.text()).toBe(`${ru.noProjects}bdvr run`)
})

test.each(Object.entries(templates))('шаблон %s открывает прошлый проект', async (_, template) => {
  const asked: string[] = []
  const two = [
    { path: '/work/bank', running: true, chosen: false },
    { path: '/work/shop', running: false, chosen: true },
  ]
  await open(template, { projects: async () => two, watch: async (path) => void asked.push(path) })
  expect(asked).toEqual(['/work/shop'])
})

test('шаблоны не знают о Tauri и не вставляют разметку из данных', () => {
  const files = import.meta.glob<string>(['./**/*.{vue,ts}', '!./**/*.test.ts'], { query: '?raw', import: 'default', eager: true })
  expect(Object.keys(files)).toContain('./default/App.vue')
  for (const [name, text] of Object.entries(files)) expect(text, name).not.toMatch(/@tauri-apps|invoke|v-html|innerHTML/)
})
