<script setup lang="ts">
import { computed } from 'vue'
import type { Project, Target, View } from '../../core'
import type { Words } from '../../words'
import type { Demand } from '../../core'
import Icon from './Icon.vue'
import Limits from './Limits.vue'
import Nav, { type Tab } from './Nav.vue'
import NewTask from './NewTask.vue'
import NextSection from './NextSection.vue'
import NowSection from './NowSection.vue'
import { usePanel, WIDTH } from './panel'
import ProjectPicker from './ProjectPicker.vue'

const { projects, path, view, words, starting } = defineProps<{
  starting?: Target
  projects: Project[]
  path: string
  view?: View
  words: Words
  tab: Tab
  mac: boolean
  selected: string
  act: (what: Demand) => Promise<boolean>
}>()
defineEmits<{ pick: [path: string]; show: [tab: Tab]; select: [id: string]; create: [from: DOMRect]; start: [target: Target] }>()

const { width, compact, toggle, grab, pull, reset } = usePanel()

const tone = computed(() => {
  if (view?.now.some((t) => t.mark === 'yours')) return 'you'
  return view?.running ? 'agent' : 'idle'
})
</script>

<template>
  <aside class="side" :class="{ mac, compact }" :style="compact || width === WIDTH ? undefined : { width: `${width}px` }">
    <!-- Место под три кнопки системы: их положение задано в tauri.conf.json. -->
    <div class="top-row" data-tauri-drag-region>
      <button type="button" class="fold" :aria-label="words.collapse" :aria-pressed="compact" @click="toggle">
        <Icon name="sidebar" />
      </button>
    </div>
    <ProjectPicker class="top" :projects="projects" :path="path" :label="words.project" :tone="tone" @pick="$emit('pick', $event)" />
    <NewTask v-if="view" :words="words" :mac="mac" @open="compact && toggle()" @create="$emit('create', $event)" />
    <div class="middle">
      <Nav v-if="view" :view="view" :words="words" :tab="tab" @show="$emit('show', $event)" />
      <NowSection v-if="view" :view="view" :words="words" :selected="selected" @select="$emit('select', $event)" />
      <NextSection v-if="view" :view="view" :words="words" :starting="starting" @chain="act({ do: 'chain', on: $event })" @start="$emit('start', $event)" />
    </div>
    <Limits v-if="view && (view.five_hours || view.week)" :five-hours="view.five_hours" :week="view.week" :words="words" />
    <div class="edge" aria-hidden="true" @pointerdown="grab" @pointermove="pull" @dblclick="reset"></div>
  </aside>
</template>

<style scoped>
aside {
  position: relative;
  display: flex;
  flex-direction: column;
  flex: none;
  width: 244px;
  margin: 8px 0 8px 8px;
  overflow: hidden;
  border-radius: 13px;
  background: var(--panel);
}

.top-row {
  display: flex;
  flex: none;
  justify-content: flex-end;
  align-items: center;
  height: 42px;
  padding: 0 7px;
}

.fold {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: var(--text-dim);
  transition: transform 120ms;
}

.fold:active {
  transform: scale(0.97);
}

.fold:hover {
  background: var(--wash);
}

.fold svg {
  width: 16px;
  height: 16px;
}

.top {
  flex: none;
  margin: 0 8px;
}

.middle {
  flex: 1;
  min-height: 0;
  overflow: hidden auto;
  padding: 0 8px 16px;
}

.edge {
  position: absolute;
  inset: 0 0 0 auto;
  width: 5px;
  cursor: col-resize;
  touch-action: none;
}

aside.compact {
  width: 56px;
}

/* Уже три кнопки системы вылезли бы за панель. */
aside.compact.mac {
  width: 76px;
}

.compact .top-row {
  justify-content: center;
}

/* Рядом с кнопками системы места нет: развернуть — ⌃⌘S или двойной щелчок по краю. */
.compact.mac .fold {
  display: none;
}
</style>
