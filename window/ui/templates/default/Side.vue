<script setup lang="ts">
import { computed } from 'vue'
import type { Project, View } from '../../core'
import type { Words } from '../../words'
import Limits from './Limits.vue'
import Nav, { type Tab } from './Nav.vue'
import NowSection from './NowSection.vue'
import ProjectPicker from './ProjectPicker.vue'

const { projects, path, view, words } = defineProps<{
  projects: Project[]
  path: string
  view?: View
  words: Words
  tab: Tab
  mac: boolean
}>()
defineEmits<{ pick: [path: string]; show: [tab: Tab] }>()

const tone = computed(() => {
  if (view?.now.some((t) => t.mark === 'yours')) return 'you'
  return view?.running ? 'agent' : 'idle'
})
</script>

<template>
  <aside :class="{ mac }">
    <!-- Место под три кнопки системы: их положение задано в tauri.conf.json. -->
    <div v-if="mac" class="lights" data-tauri-drag-region></div>
    <ProjectPicker class="top" :projects="projects" :path="path" :label="words.project" :tone="tone" @pick="$emit('pick', $event)" />
    <div class="middle">
      <Nav v-if="view" :view="view" :words="words" :tab="tab" @show="$emit('show', $event)" />
      <NowSection v-if="view" :view="view" :words="words" />
    </div>
    <Limits v-if="view && (view.five_hours || view.week)" :five-hours="view.five_hours" :week="view.week" :words="words" />
  </aside>
</template>

<style scoped>
aside {
  display: flex;
  flex-direction: column;
  flex: none;
  width: 244px;
  margin: 8px 0 8px 8px;
  overflow: hidden;
  border-radius: 13px;
  background: var(--panel);
}

.lights {
  flex: none;
  height: 42px;
}

.top {
  flex: none;
  margin: 8px 8px 4px;
}

.mac .top {
  margin-top: 0;
}

.middle {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 8px 8px 16px;
}

@media (max-width: 900px) {
  aside {
    width: 56px;
  }

  /* Уже три кнопки системы вылезли бы за панель. */
  aside.mac {
    width: 76px;
  }
}
</style>
