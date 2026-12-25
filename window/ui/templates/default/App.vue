<script setup lang="ts">
import { nextTick, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import type { Core, Demand, Project, View } from '../../core'
import { slide } from '../../motion'
import { refused, type Words } from '../../words'
import Caption from './Caption.vue'
import Card from './Card.vue'
import Empty from './Empty.vue'
import Header from './Header.vue'
import ListView from './queue/ListView.vue'
import type { Tab } from './Nav.vue'
import Page from './Page.vue'
import Path from './Path.vue'
import { usePlace } from './place'
import Side from './Side.vue'
import StatusLine from './StatusLine.vue'
import TaskList from './TaskList.vue'
import Views, { type Show } from './Views.vue'
import './colors.css'
import './base.css'

/** Разделы в том порядке, в каком стоят слева. */
const TABS: Tab[] = ['queue', 'tasks']
const { core, words, start } = defineProps<{ core: Core; words: Words; start?: Show }>()
const projects = shallowRef<Project[]>()
const path = ref('')
const view = shallowRef<View>()
const trouble = ref('')
async function attempt(what: () => Promise<void>) {
  trouble.value = ''
  try {
    await what()
  } catch (e) {
    trouble.value = refused(words, e)
  }
}

const { chosen, tab, show, selected, history, look, select } = usePlace(view, (id) => attempt(() => core.look(id)), start)
const inspector = ref(true)
const list = useTemplateRef('list')
const card = useTemplateRef('card')

function receive(fresh: View) {
  view.value = fresh
  // Пока человек не выбрал сам: первая ждущая его, а без неё идущая. Дальше выбор не прыгает.
  const first = fresh.now.find((t) => t.mark === 'yours') ?? fresh.now[0]
  if (!selected.value && first) look(first.id)
}

async function inspect(on = !inspector.value) {
  if (on === inspector.value) return
  inspector.value = on
  await nextTick()
  if (card.value) slide(card.value.$el)
}

const open = (next: string) =>
  attempt(() => {
    path.value = next
    view.value = undefined
    selected.value = ''
    history.clear()
    return core.watch(next, receive)
  })

const act = (what: Demand) => attempt(() => core.act(path.value, what))
// Отказ ответу и копированию показывает сама карточка.
const send = (issue: string, text: string) => core.act(path.value, { do: 'answer', issue, text })
const copy = (session: string | null) => core.copy(path.value, session)
// Enter открывает карточку, даже если инспектор спрятан.
const reveal = (id: string) => (select(id), inspect(true))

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
    <Empty v-if="projects && !projects.length" :words="words" />
    <div v-else class="window" data-tauri-drag-region>
      <Side v-if="projects" :projects="projects" :path="path" :view="view" :words="words" :tab="tab" :mac="core.system === 'mac'" @pick="open" @show="history.visit(() => (chosen = $event))" />
      <main data-tauri-drag-region>
        <Header
          v-if="view"
          :view="view"
          :words="words"
          :tab="tab"
          :back="history.canBack.value"
          :forward="history.canForward.value"
          :inspector="inspector"
          @act="act"
          @back="history.back"
          @forward="history.forward"
          @search="list?.find()"
          @inspect="inspect()"
        />
        <template v-if="view && tab === 'queue'">
          <Views :show="show" :words="words" @pick="history.visit(() => (show = $event))" />
          <Path :view="view" :words="words" :selected="selected" />
          <StatusLine :view="view" :words="words" :selected="selected" />
        </template>
        <p v-for="why in trouble ? [trouble] : (view?.troubles ?? [])" :key="why" class="trouble">{{ why }}</p>
        <Page v-if="view" :key="path" :at="TABS.indexOf(tab)">
          <ListView v-if="tab === 'queue' && show === 'list'" ref="list" v-bind="{ view, words, selected }" :system="core.system" @select="select" @open="reveal" @act="act" @copy="(s) => attempt(() => copy(s))" />
          <TaskList v-else ref="list" :view="view" :words="words" :tab="tab" :selected="selected" @select="select" />
        </Page>
      </main>
      <Card v-if="inspector && view?.card && view.card.id === selected" ref="card" :key="`${path} ${selected}`" :card="view.card" :view="view" :words="words" :send="send" :copy="copy" />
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
</style>
