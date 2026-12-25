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
  queue: [],
  sections: [],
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

const tasks = Array.from({ length: 2000 }, (_, i) => ({
  id: `shop-${i + 1}`,
  number: `${i + 1}`,
  title: `задача ${i + 1}`,
  mark: 'ready' as const,
  words: '',
  complexity: 'hard' as const,
  depth: 0,
  program: false,
  step: null,
}))
const many: View = { ...view, progress: null, sections: [{ mark: 'ready', name: 'Можно начать', count: 2000, rows: tasks }] }

async function listed(template: (typeof templates)[keyof typeof templates]) {
  let send: (view: View) => void = () => {}
  const page = await open(template, {
    ...core,
    watch: async (_, on) => {
      send = on
      on(many)
    },
  })
  const press = async (key: string) => {
    window.dispatchEvent(new KeyboardEvent('keydown', { key }))
    await flushPromises()
  }
  const rows = () => page.findAll('[role="option"]')
  const selected = () => rows().filter((r) => r.attributes('aria-selected') === 'true').map((r) => r.text())
  return { page, send: (view: View) => send(view), press, rows, selected }
}

test.each(Object.entries(templates))('шаблон %s рисует часть длинного списка и ищет в нём', async (_, template) => {
  const { page, press, rows } = await listed(template)
  expect(rows().length).toBeGreaterThan(0)
  expect(rows().length).toBeLessThanOrEqual(100)

  await page.find('input[type="search"]').setValue('1999')
  expect(rows().map((r) => r.text())).toEqual(['1999задача 1999'])
  await page.find('input[type="search"]').setValue('такой нет')
  expect(page.text()).toContain(ru.nothingFound)
  await press('Escape')
  expect(rows().length).toBeGreaterThan(1)
  page.unmount()
})

test.each(Object.entries(templates))('шаблон %s держит выбор и прокрутку при новом снимке', async (_, template) => {
  const { page, send, press, selected } = await listed(template)
  for (let i = 0; i < 30; i++) await press('ArrowDown')
  await press('ArrowUp')
  expect(selected()).toEqual(['29задача 29'])
  const scroller = page.find('.scroller').element
  const scrolled = scroller.scrollTop

  send({ ...many, troubles: [] })
  await flushPromises()
  expect(selected()).toEqual(['29задача 29'])
  expect(scroller.scrollTop).toBe(scrolled)
  page.unmount()
})
