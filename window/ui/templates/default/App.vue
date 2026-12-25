<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import type { Core, Project, View } from '../../core'
import type { Words } from '../../words'
import Header from './Header.vue'
import type { Tab } from './Nav.vue'
import Side from './Side.vue'
import TaskList from './TaskList.vue'
import './colors.css'
import './base.css'

const { core, words } = defineProps<{ core: Core; words: Words }>()
const projects = shallowRef<Project[]>()
const path = ref('')
const view = shallowRef<View>()
const trouble = ref('')
const chosen = ref<Tab>()
// Пока человек не выбрал сам: очередь, а без неё задачи.
const tab = computed<Tab>(() => chosen.value ?? (view.value?.progress ? 'queue' : 'tasks'))

async function attempt(what: () => Promise<void>) {
  trouble.value = ''
  try {
    await what()
  } catch (e) {
    trouble.value = String(e)
  }
}

const open = (next: string) =>
  attempt(() => {
    path.value = next
    view.value = undefined
    return core.watch(next, (fresh) => (view.value = fresh))
  })

onMounted(() =>
  attempt(async () => {
    const all = await core.projects()
    projects.value = all
    const first = all.find((p) => p.chosen) ?? all.find((p) => p.running) ?? all[0]
    if (first) await open(first.path)
  }),
)
</script>

<template>
  <div v-if="projects && !projects.length" class="empty">
    <p>{{ words.noProjects }}</p>
    <code>bdvr run</code>
  </div>
  <div v-else class="window">
    <Side v-if="projects" :projects="projects" :path="path" :view="view" :words="words" :tab="tab" @pick="open" @show="chosen = $event" />
    <main>
      <Header v-if="view" :view="view" :words="words" :tab="tab" />
      <p v-for="why in trouble ? [trouble] : (view?.troubles ?? [])" :key="why" class="trouble">{{ why }}</p>
      <TaskList v-if="view" :key="`${path} ${tab}`" :view="view" :words="words" :tab="tab" />
    </main>
  </div>
</template>

<style scoped>
.window {
  display: flex;
  height: 100vh;
}

main {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

.trouble {
  padding: 4px 16px;
  color: var(--you-text);
}

.empty {
  display: grid;
  place-content: center;
  justify-items: center;
  gap: 12px;
  height: 100vh;
  padding: 24px;
  text-align: center;
}

code {
  padding: 4px 12px;
  border-radius: var(--radius);
  background: var(--panel-strong);
  font-family: ui-monospace, Menlo, Consolas, monospace;
  user-select: text;
  -webkit-user-select: text;
}
</style>
