<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from 'vue'
import type { Core, Demand, Project, View } from '../../core'
import { refused, type Words } from '../../words'
import Caption from './Caption.vue'
import Header from './Header.vue'
import Inspector from './inspector/Inspector.vue'
import { useInspector } from './inspector/shown'
import type { Tab } from './Nav.vue'
import Page from './Page.vue'
import Side from './Side.vue'
import TaskList from './TaskList.vue'
import './colors.css'
import './base.css'

/** Разделы в том порядке, в каком стоят слева. */
const TABS: Tab[] = ['queue', 'tasks']
const { core, words } = defineProps<{ core: Core; words: Words }>()
const projects = shallowRef<Project[]>()
const path = ref('')
const view = shallowRef<View>()
const trouble = ref('')
const chosen = ref<Tab>()
const selected = ref('')
// Пока человек не выбрал сам: очередь, а без неё задачи.
const tab = computed<Tab>(() => chosen.value ?? (view.value?.progress ? 'queue' : 'tasks'))

async function attempt(what: () => Promise<void>) {
  trouble.value = ''
  try {
    await what()
  } catch (e) {
    trouble.value = refused(words, e)
  }
}

function select(id: string) {
  selected.value = id
  return attempt(() => core.look(id))
}

function show(fresh: View) {
  view.value = fresh
  // Пока человек не выбрал сам: первая ждущая его, а без неё идущая. Дальше выбор не прыгает.
  const first = fresh.now.find((t) => t.mark === 'yours') ?? fresh.now[0]
  if (!selected.value && first) select(first.id)
}

const open = (next: string) =>
  attempt(() => {
    path.value = next
    view.value = undefined
    selected.value = ''
    return core.watch(next, show)
  })

const act = (what: Demand) => attempt(() => core.act(path.value, what))
// Отказ поручению и копированию показывает сам инспектор.
const tell = (what: Demand) => core.act(path.value, what)
const copy = (session: string | null) => core.copy(path.value, session)
const card = computed(() => (view.value?.card?.id === selected.value ? view.value.card : null))
const { hidden, width, arrive, toggle } = useInspector(card)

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
  <div class="frame">
    <Caption v-if="core.system === 'windows'" :words="words" :act="core.window" />
    <div v-if="projects && !projects.length" class="empty">
      <div class="grip" data-tauri-drag-region></div>
      <p>{{ words.noProjects }}</p>
      <code>bdvr run</code>
    </div>
    <div v-else class="window" data-tauri-drag-region>
      <Side v-if="projects" :projects="projects" :path="path" :view="view" :words="words" :tab="tab" :mac="core.system === 'mac'" @pick="open" @show="chosen = $event" />
      <main data-tauri-drag-region>
        <Header v-if="view" :view="view" :words="words" :tab="tab" :hidden="hidden && !!card" @act="act" @show="toggle" />
        <p v-for="why in trouble ? [trouble] : (view?.troubles ?? [])" :key="why" class="trouble">{{ why }}</p>
        <Page v-if="view" :key="path" :at="TABS.indexOf(tab)">
          <TaskList :view="view" :words="words" :tab="tab" :selected="selected" @select="select" />
        </Page>
      </main>
      <Inspector
        v-if="view && card && !hidden"
        :key="`${path} ${selected}`"
        v-model:width="width"
        :card="card"
        :view="view"
        :words="words"
        :system="core.system"
        :arrive="arrive"
        :tell="tell"
        :copy="copy"
        @hide="toggle"
      />
    </div>
  </div>
</template>

<style scoped>
.frame {
  display: flex;
  flex-direction: column;
  height: 100vh;
}

.window {
  display: flex;
  flex: 1;
  min-height: 0;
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
  flex: 1;
  padding: 24px;
  text-align: center;
}

/* Без проектов шапки нет, а окно всё равно таскают за верх. */
.grip {
  position: fixed;
  inset: 0 0 auto;
  height: 40px;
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
