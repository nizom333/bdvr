<script lang="ts">
import type { IconName } from '../Icon.vue'

export interface Item {
  value: string
  label: string
  icon?: IconName
  disabled?: boolean
  /** Черта над пунктом. */
  line?: boolean
}
</script>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, onUnmounted, ref, useId, useTemplateRef } from 'vue'
import { grow, shrink, type Growth } from '../../../motion'
import Icon from '../Icon.vue'
import { place, type Rect } from './place'

/** Всплывающий список для `Choice` и `Menu`. `chosen` есть — это выбор из вариантов, нет — меню. */
const { items, chosen, anchor, label } = defineProps<{ items: Item[]; chosen?: string; anchor: Rect; label: string }>()
const emit = defineEmits<{ pick: [value: string]; close: [] }>()

const id = useId()
const list = useTemplateRef('list')
const active = ref(items.findIndex((i) => i.value === chosen))
const marks = computed(() => chosen !== undefined || items.some((i) => i.icon))
const growth: Growth = chosen === undefined ? 'menu' : 'window'
let away = () => {}
let typed = ''
let typing: ReturnType<typeof setTimeout> | undefined
let before: Element | null = null

function show(at: number) {
  active.value = at
  // В jsdom прокрутки нет.
  document.getElementById(`${id}-${at}`)?.scrollIntoView?.({ block: 'nearest' })
}

/** Первый доступный пункт от `from` в сторону `step`. */
function step(from: number, step: 1 | -1) {
  for (let at = from; at >= 0 && at < items.length; at += step) if (!items[at]!.disabled) return show(at)
}

function pick(at: number) {
  const item = items[at]
  if (item && !item.disabled) emit('pick', item.value)
}

function type(letter: string) {
  clearTimeout(typing)
  typing = setTimeout(() => (typed = ''), 700)
  typed += letter.toLowerCase()
  // Одна и та же буква подряд перебирает пункты на неё, разные — уточняют название.
  const same = [...typed].every((c) => c === typed[0])
  const sought = same ? typed[0]! : typed
  const from = Math.max(active.value, 0) + (same && active.value >= 0 ? 1 : 0)
  const order = items.map((_, i) => (from + i) % items.length)
  const found = order.find((i) => !items[i]!.disabled && items[i]!.label.toLowerCase().startsWith(sought))
  if (found !== undefined) show(found)
}

function key(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey) return
  // Пока список открыт, клавиши только его: задачи под ним стрелками не ходят.
  e.stopPropagation()
  e.preventDefault()
  if (e.key === 'ArrowDown') step(active.value + 1, 1)
  else if (e.key === 'ArrowUp') step(active.value < 0 ? items.length - 1 : active.value - 1, -1)
  else if (e.key === 'Home') step(0, 1)
  else if (e.key === 'End') step(items.length - 1, -1)
  else if (e.key === 'Enter' || (e.key === ' ' && !typed)) pick(active.value)
  else if (e.key === 'Escape' || e.key === 'Tab') emit('close')
  else if (e.key.length === 1) type(e.key)
}

const close = () => emit('close')

onMounted(() => {
  before = document.activeElement
  const box = list.value!
  // Свойствами, а не атрибутом style: его запрещает CSP окна.
  box.style.minWidth = `${anchor.right - anchor.left}px`
  const at = place(anchor, { width: box.offsetWidth, height: box.scrollHeight }, { width: window.innerWidth, height: window.innerHeight }, anchor.bottom > anchor.top ? 4 : 0)
  Object.assign(box.style, { left: `${at.left}px`, top: `${at.top}px`, maxHeight: `${at.maxHeight}px` })
  box.focus()
  show(active.value)
  grow(box, anchor, growth)
  window.addEventListener('resize', close)
  window.addEventListener('blur', close)
})
onBeforeUnmount(() => {
  away = shrink(list.value!, anchor, growth)
  clearTimeout(typing)
  window.removeEventListener('resize', close)
  window.removeEventListener('blur', close)
  if (before instanceof HTMLElement) before.focus()
})
onUnmounted(() => away())
</script>

<template>
  <Teleport to="body">
    <div class="shade" @mousedown.prevent="close" @contextmenu.prevent="close"></div>
    <ul
      ref="list"
      class="popup"
      tabindex="-1"
      :role="chosen === undefined ? 'menu' : 'listbox'"
      :aria-label="label"
      :aria-activedescendant="active < 0 ? undefined : `${id}-${active}`"
      @keydown="key"
      @contextmenu.prevent
    >
      <template v-for="(item, i) in items" :key="item.value">
        <li v-if="item.line" class="line" role="separator"></li>
        <li
          :id="`${id}-${i}`"
          :role="chosen === undefined ? 'menuitem' : 'option'"
          :aria-selected="chosen === undefined ? undefined : item.value === chosen"
          :aria-disabled="item.disabled || undefined"
          :class="{ active: i === active }"
          @mousemove="item.disabled || (active = i)"
          @mousedown.prevent
          @click="pick(i)"
        >
          <span v-if="marks" class="mark">
            <Icon v-if="item.value === chosen" name="done" />
            <Icon v-else-if="item.icon" :name="item.icon" />
          </span>
          <span class="label">{{ item.label }}</span>
        </li>
      </template>
    </ul>
  </Teleport>
</template>

<style scoped>
.shade {
  position: fixed;
  inset: 0;
  z-index: 9;
}

.popup {
  position: fixed;
  z-index: 10;
  max-width: min(360px, calc(100vw - 16px));
  margin: 0;
  padding: 5px;
  overflow: hidden auto;
  border-radius: 11px;
  background: var(--menu);
  box-shadow: var(--shadow);
  outline: 0;
}

li[id] {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 23px;
  padding: 2px 8px;
  border-radius: 6px;
}

.active {
  background: var(--select);
}

li[aria-disabled] {
  color: var(--text-dim);
}

.line {
  height: 1px;
  margin: 2px 9px;
  background: var(--line);
}

.mark {
  display: flex;
  flex: none;
  width: 14px;
}

.mark svg {
  width: 14px;
  height: 14px;
}

.label {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
</style>
