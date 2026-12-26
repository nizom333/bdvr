<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue'
import Access from './Access.vue'
import type { Core, Demand, Project, View } from '../../core'
import type { Words } from '../../words'
import { useAttempt } from './attempt'
import Caption from './Caption.vue'
import Create from './create/Create.vue'
import type { Kind } from './create/draft'
import Empty from './Empty.vue'
import Foreseen from './Foreseen.vue'
import Header from './Header.vue'
import ListView from './queue/ListView.vue'
import Scheme from './queue/Scheme.vue'
import Branch from './inspector/Branch.vue'
import Inspector from './inspector/Inspector.vue'
import { useInspector } from './inspector/shown'
import type { Tab } from './Nav.vue'
import Page from './Page.vue'
import Path from './Path.vue'
import { usePlace } from './place'
import { usePlayback } from './playback'
import Kanban from './queue/Kanban.vue'
import Timeline from './queue/Timeline.vue'
import Side from './Side.vue'
import StatusLine from './StatusLine.vue'
import type { By } from './tasks/arrange'
import Chosen from './tasks/Chosen.vue'
import Table from './tasks/Table.vue'
import Views, { type Show } from './Views.vue'
import './colors.css'
import './base.css'

/** Разделы в том порядке, в каком стоят слева. */
const TABS: Tab[] = ['queue', 'tasks']
/** `start`, `first`, `kind` и `chosen` — с какого вида, задачи, формы и набора открыть: так снимают образцы. */
const { core, words, start, first: opens, kind, chosen: preset } = defineProps<{ core: Core; words: Words; start?: Show; first?: string; kind?: Kind; chosen?: string[] }>()
const projects = shallowRef<Project[]>()
const path = ref('')
const view = shallowRef<View>()
const { trouble, attempt } = useAttempt(words)

const { chosen, tab, show, board, toList, selected, floor, history, look, select } = usePlace(view, (id) => attempt(() => core.look(id)), start)
// Набор на образце есть только в разделе задач: с него и начинают.
if (preset) chosen.value = 'tasks'
const list = useTemplateRef('list')
const header = useTemplateRef('header')
/** Поиск, раскладка и набор выбранных таблицы задач переживают переход в другой раздел. */
const query = ref('')
const by = ref<By>('state')
const picked = ref<string[]>(preset ?? [])
const rows = computed(() => new Map([...(view.value?.sections ?? []).flatMap((s) => s.rows), ...(view.value?.done ?? [])].map((r) => [r.id, r])))
const chosenRows = computed(() => (tab.value === 'tasks' ? picked.value.flatMap((id) => rows.value.get(id) ?? []) : []))
const many = computed(() => chosenRows.value.length > 1)
// Узкому окну колонка справа легла бы поверх таблицы: тогда тоже полоса снизу. Ширина — как в panel.css.
const narrow = ref(window.innerWidth < 1185)
const resized = () => (narrow.value = window.innerWidth < 1185)
onMounted(() => window.addEventListener('resize', resized))
onBeforeUnmount(() => window.removeEventListener('resize', resized))
watch(path, () => ((picked.value = preset ?? []), (query.value = '')))
const check = (title: string) => core.compose.check({ bug: false, title, details: '', criteria: [], files: [], complexity: null, risky: false, stop: false, urgent: false, epic: null, shot: null, log: null })
const find = () => toList().then(() => (tab.value === 'tasks' ? header.value?.find() : list.value?.find()))
const { clock, at, shown, play, stop } = usePlayback(view, words)

let seen = false
function receive(fresh: View) {
  view.value = fresh
  if (kind && !seen) creating.value = new DOMRect()
  seen = true
  // Пока человек не выбрал сам: первая ждущая его, а без неё идущая. Дальше выбор не прыгает.
  const first = fresh.now.find((t) => t.mark === 'yours') ?? fresh.now[0]
  if (!selected.value && first) look(opens ?? first.id)
}

const open = (next: string) =>
  attempt(() => {
    creating.value = undefined
    path.value = next
    view.value = undefined
    selected.value = ''
    history.clear()
    return core.watch(next, receive)
  })

const act = (what: Demand) => attempt(() => core.act(path.value, what))
// Отказ поручению и копированию показывает сам инспектор.
const tell = (what: Demand) => core.act(path.value, what)
const copy = (session: string | null) => core.copy(path.value, session)
const take = (session: string) => attempt(() => copy(session))
const card = computed(() => (view.value?.card?.id === selected.value ? view.value.card : null))
const { hidden, width, arrive, toggle } = useInspector(card)
const reveal = (id: string) => (select(id), hidden.value && toggle()) // Enter открывает карточку, даже у спрятанного инспектора.
/** Откуда растёт форма новой задачи; нет — закрыта. */
const creating = shallowRef<DOMRect>()
const openTask = (id: string) => ((creating.value = undefined), history.visit(() => (chosen.value = 'tasks')), reveal(id))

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
      <Side v-if="projects" :projects="projects" :path="path" :view="view" :words="words" :tab="creating ? ('' as typeof tab) : tab" :mac="core.system === 'mac'" :selected="creating ? '' : selected" :act="act" :copy="take" @pick="open" @show="(to) => ((creating = undefined), history.visit(() => (chosen = to)))" @select="(id) => ((creating = undefined), select(id))" @create="creating ??= $event" />
      <Create v-if="view && creating" :key="path" v-bind="{ core, words, view, path }" :from="creating" :start="kind" @act="act" @open="openTask" @search="((creating = undefined), find())" @close="creating = undefined" />
      <main v-show="!creating" data-tauri-drag-region>
        <Header
          v-if="view"
          ref="header"
          v-model:query="query"
          v-model:by="by"
          :view="view"
          :words="words"
          :tab="tab"
          :back="history.canBack.value"
          :forward="history.canForward.value"
          :inspector="!hidden"
          @act="act"
          @back="history.back"
          @forward="history.forward"
          @search="find"
          @inspect="toggle"
        />
        <Foreseen :at="at">
          <template v-if="view && tab === 'queue'">
            <Views :show="show" :words="words" @pick="history.visit(() => (show = $event))" />
            <Path :view="shown!" :words="words" :selected="selected" />
            <StatusLine :view="shown!" :words="words" :selected="selected" />
          </template>
          <p v-for="why in trouble ? [trouble] : (view?.troubles ?? [])" :key="why" class="trouble">{{ why }}</p>
          <Access v-if="!view && !trouble" :words="words" :mac="core.system === 'mac'" />
          <Page v-if="view" :key="path" :at="TABS.indexOf(tab)">
            <Kanban v-if="board" :view="shown!" :words="words" :selected="selected" :system="core.system" :tell="tell" :copy="copy" @select="select" />
            <Scheme v-else-if="tab === 'queue' && show === 'scheme'" v-bind="{ words, selected, floor }" :view="shown!" @select="select" @floor="(key) => ((floor = key), hidden && toggle())" />
            <ListView v-else-if="tab === 'queue' && show === 'list'" ref="list" v-bind="{ words, selected }" :view="shown!" :system="core.system" @select="select" @open="reveal" @act="act" @copy="(s) => attempt(() => copy(s))" />
            <Table v-else v-model:query="query" :barred="many && (hidden || narrow)" v-model:picked="picked" v-bind="{ view, words, by, selected, check, tell }" @select="select" @open="reveal" />
            <Timeline v-if="tab === 'queue' && (view.places.length || view.forecast)" :view="view" :words="words" :now="clock" :at="at" @select="select" @play="play" @stop="stop" />
          </Page>
        </Foreseen>
      </main>
      <Chosen v-if="view && many && !creating" v-model:width="width" v-bind="{ words, tell }" :key="`${hidden || narrow}`" :rows="chosenRows" :bar="hidden || narrow" @done="picked = []" />
      <Branch v-else-if="view && floor && !hidden && !creating" v-model:width="width" v-bind="{ view, words, selected }" :floor="floor" @select="select" @hide="floor = undefined" />
      <Inspector
        v-else-if="view && card && !hidden && !creating"
        :key="`${path} ${selected}`"
        v-model:width="width"
        v-bind="{ card, view, words, arrive, tell, copy }"
        :system="core.system"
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
</style>
