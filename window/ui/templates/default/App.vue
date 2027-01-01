<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, provide, ref, shallowRef, useTemplateRef, watch } from 'vue'
import Access from './Access.vue'
import type { Core, Demand, Popped, Project, Target, View } from '../../core'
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
import { useCard } from './inspector/card'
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
import Start from './start/Start.vue'
import StatusLine from './StatusLine.vue'
import Criteria from './session/Criteria.vue'
import Session from './session/Session.vue'
import { OpenTask } from './session/inject'
import Task from './task/Task.vue'
import Changes from './read/Changes.vue'
import LandPanel from './read/LandPanel.vue'
import { useReview } from './read/review'
import Tasks from './session/Tasks.vue'
import { useSession, type Mode } from './session/useSession'
import type { By } from './tasks/arrange'
import Board from './tasks/Board.vue'
import Fixes from './tasks/Fixes.vue'
import { useFixes } from './tasks/fixes'
import Chosen from './tasks/Chosen.vue'
import Table from './tasks/Table.vue'
import Views, { type Show } from './Views.vue'
import './colors.css'
import './base.css'

/** Разделы в том порядке, в каком стоят слева. */
const TABS: Tab[] = ['queue', 'tasks']
/** `start`, `first`, `session`, `kind`, `chosen` и `cards` (задачи досками) — с чего открыть: так снимают образцы. `popped` — это отдельное окно задачи или её сессии. */
const { core, words, start, first: opens, session, popped, kind, chosen: preset, cards: asBoard, starts } = defineProps<{ core: Core; words: Words; start?: Show; first?: string; session?: Mode; popped?: Popped; kind?: Kind; chosen?: string[]; cards?: boolean; starts?: Target }>()
const projects = shallowRef<Project[]>()
const path = ref('')
const view = shallowRef<View>()
const { trouble, attempt } = useAttempt(words)

const { chosen, tab, show, board, toList, selected, floor, history, look, select } = usePlace(view, (id) => attempt(() => core.look(id)), start)
// Набор на образце есть только в разделе задач: с него и начинают.
if (preset || asBoard) chosen.value = 'tasks'
/** Чей экран «Начать» открыт вместо раздела; `named` — его название для шапки. */
const starting = shallowRef<Target | undefined>(starts)
const named = shallowRef<{ title: string; state: string }>()
const startOf = (target: Target) => ((creating.value = undefined), close(), (chosen.value = 'queue'), (starting.value = target))
watch(starting, () => (named.value = undefined))
const list = useTemplateRef('list')
const header = useTemplateRef('header')
/** Поиск, раскладка и набор выбранных таблицы задач переживают переход в другой раздел. */
const query = ref('')
const by = ref<By>('state')
const kanban = ref(!!asBoard)
/** На доске справа «Поправить до очереди»; карточку задачи открывают Enter или двойным щелчком. */
const opened = ref(false)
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
const boarded = computed(() => tab.value === 'tasks' && kanban.value)
const fixing = useFixes(core, words, () => path.value, () => view.value, () => boarded.value)
watch([path, tab, kanban], () => (opened.value = false))
const find = () => toList().then(() => (tab.value === 'tasks' ? header.value?.find() : list.value?.find()))
const { clock, at, shown, play, stop } = usePlayback(view, words)

let seen = false
function receive(fresh: View) {
  view.value = fresh
  if (kind && !seen) creating.value = new DOMRect()
  seen = true
  // Пока человек не выбрал сам: первая ждущая его, а без неё идущая. Дальше выбор не прыгает.
  const first = fresh.now.find((t) => t.mark === 'yours') ?? fresh.now[0]
  const waits = first?.mark === 'yours' || popped || opens ? undefined : fresh.land?.id
  const next = popped?.issue ?? opens ?? waits ?? first?.id
  if (!selected.value && next) look(next)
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
const card = useCard(view, selected)
const { hidden, width, arrive, toggle } = useInspector(card)
const reveal = (id: string) => ((opened.value = true), select(id), hidden.value && toggle()) // Enter открывает карточку, даже у спрятанного инспектора.
/** Откуда растёт форма новой задачи; нет — закрыта. */
const creating = shallowRef<DOMRect>()
const openTask = (id: string) => ((creating.value = undefined), history.visit(() => (chosen.value = 'tasks')), reveal(id))

async function windowed(issue: string, from?: Element) {
  const row = view.value?.queue.find((r) => r.id === issue) ?? rows.value.get(issue)
  if (!row) return
  const box = from?.getBoundingClientRect()
  const at = box && ([window.screenX + box.x, window.screenY + box.y, box.width, box.height] as [number, number, number, number])
  await attempt(() => core.popout({ path: path.value, issue, task: true, from: at }, words.taskWindow.title(row.number, row.title)))
}
provide(OpenTask, windowed)

const popout = () =>
  attempt(async () => {
    const at = card.value
    if (!at?.session) return
    await core.popout({ path: path.value, issue: at.id }, words.session.title(at.number, at.title))
    close()
  })
const { mode, open: openSession, close, full } = useSession(session, selected, select, popout)
// Переход в другой раздел или вид закрывает сессию: на её месте должно быть то, что выбрали.
watch([chosen, show], () => (close(), chosen.value !== 'queue' && (starting.value = undefined)))
watch(path, (_, old) => old && (starting.value = undefined))
// Форма новой задачи и сессия занимают одно место: открытая последней убирает другую.
watch(creating, (from) => from && close())
watch(mode, (now) => now && (creating.value = undefined))
/** Что ждёт «Влить» у выбранного: эпик или задача на остановке. */
const landing = computed(() => (view.value?.land && selected.value === view.value.land.id ? view.value.land : null))
const sheet = shallowRef<{ issue: string; from: DOMRect; first?: string }>()
const reviewed = computed(() => sheet.value?.issue ?? landing.value?.id ?? (card.value?.ask?.kind === 'held' ? card.value.id : undefined))
const stamp = () => `${card.value?.ask?.since} ${landing.value?.since}`
const changed = useReview(core, words, () => path.value, () => reviewed.value, stamp)
const openSheet = (from: DOMRect, first?: string) => {
  const issue = landing.value?.id ?? card.value?.id
  if (issue) sheet.value = { issue, from, first }
}
const sheetTitle = computed(() => {
  if (landing.value) return words.read.epic(landing.value.title)
  return card.value ? words.read.task(card.value.number, card.value.title) : ''
})
/** Чем согласие на листе подтверждается; `null` — вливать отсюда нечего. */
const sheetLand = computed(() => {
  if (landing.value) return { since: landing.value.since, before: 'merge' as const }
  return card.value?.ask?.kind === 'held' ? { since: card.value.ask.since, before: card.value.ask.before ?? ('merge' as const) } : null
})
watch([path, selected], () => (sheet.value = undefined))

onMounted(() =>
  attempt(async () => {
    if (popped) return void (await open(popped.path))
    // Отдельное окно вернуло сессию: она открывается здесь, в своём проекте.
    await core.returned(async (back) => {
      if (back.path !== path.value) await open(back.path)
      openSession(back.issue)
    })
    const all = await core.projects()
    projects.value = all
    const first = all.find((p) => p.chosen) ?? all.find((p) => p.running) ?? all[0]
    if (first) await open(first.path)
  }),
)
</script>

<template>
  <div v-if="popped" class="frame popped">
    <p v-if="core.system === 'mac'" class="titlebar" data-tauri-drag-region>{{ card ? (popped.task ? words.taskWindow : words.session).title(card.number, card.title) : '' }}</p>
    <p v-if="trouble" class="trouble">{{ trouble }}</p>
    <Task v-if="popped.task && view && card" v-bind="{ card, view, words, core, popped }" />
    <Session v-else-if="!popped.task && view" v-bind="{ card, view, words, core, path }" mode="window" @popin="attempt(() => core.popin({ path, issue: popped!.issue }))" />
  </div>
  <div v-else class="frame">
    <Caption v-if="core.system === 'windows'" :words="words" :act="core.window" />
    <Empty v-if="projects && !projects.length" :words="words" />
    <div v-else class="window" data-tauri-drag-region>
      <Side v-if="projects" v-show="mode !== 'full'" :projects="projects" :path="path" :view="view" :words="words" :tab="creating || starting ? ('' as typeof tab) : tab" :mac="core.system === 'mac'" :selected="creating ? '' : selected" :act="act" @pick="open" @show="(to) => ((creating = undefined), (starting = undefined), history.visit(() => (chosen = to)))" :starting="starting" @start="startOf" @select="(id) => ((creating = undefined), select(id))" @create="creating ??= $event" />
      <Create v-if="view && creating" :key="path" v-bind="{ core, words, view, path }" :from="creating" :start="kind" @act="act" @open="openTask" @search="((creating = undefined), find())" @close="creating = undefined" />
      <main v-show="!creating" data-tauri-drag-region>
        <Header
          v-if="view"
          ref="header"
          v-model:query="query"
          v-model:by="by"
          v-model:kanban="kanban"
          v-show="mode !== 'full'"
          :view="view"
          :words="words"
          :tab="tab"
          :back="!!starting || history.canBack.value"
          :named="starting ? (named ?? { title: '', state: '' }) : undefined"
          @waiting="view.begins && startOf(view.begins.target)"
          :forward="history.canForward.value"
          :inspector="mode ? null : !hidden"
          @act="act"
          @back="starting ? (starting = undefined) : history.back()"
          @forward="history.forward"
          @search="find"
          @inspect="toggle"
        />
        <div v-if="view && mode" class="agent-view" :class="mode">
          <div v-show="mode === 'split'" class="column">
            <Tasks :rows="view.queue" :words="words" :selected="selected" @select="select" />
            <Criteria v-if="card" :card="card" :words="words" @changes="openSheet" />
          </div>
          <Session v-bind="{ card, view, words, core, path, mode }" @popout="popout" @full="full" @close="close" />
        </div>
        <Start v-else-if="view && starting" :key="`${path} ${JSON.stringify(starting)}`" v-bind="{ core, words, path, view, selected, tell }" :target="starting" @select="select" @named="(title, state) => (named = { title, state })" />
        <Foreseen v-else :at="at">
          <template v-if="view && tab === 'queue'">
            <Views :show="show" :words="words" @pick="history.visit(() => (show = $event))" />
            <Path :view="shown!" :words="words" :selected="selected" />
            <StatusLine :view="shown!" :words="words" :selected="selected" />
          </template>
          <p v-for="why in trouble ? [trouble] : (view?.troubles ?? [])" :key="why" class="trouble">{{ why }}</p>
          <Access v-if="!view && !trouble" :words="words" :mac="core.system === 'mac'" />
          <Page v-if="view" :key="path" :at="TABS.indexOf(tab)">
            <Kanban v-if="board" :view="shown!" :words="words" :selected="selected" :system="core.system" :tell="tell" @select="select" />
            <Scheme v-else-if="tab === 'queue' && show === 'scheme'" v-bind="{ words, selected, floor }" :view="shown!" @select="select" @floor="(key) => ((floor = key), hidden && toggle())" />
            <ListView v-else-if="tab === 'queue' && show === 'list'" ref="list" v-bind="{ words, selected }" :view="shown!" @select="select" @open="reveal" @act="act" @copy="(s) => attempt(() => copy(s))" />
            <Board v-else-if="boarded" v-model:picked="picked" v-bind="{ view, words, selected, query, tell }" :mac="core.system === 'mac'" @select="select" @open="reveal" />
            <Table v-else v-model:query="query" :barred="many && (hidden || narrow)" v-model:picked="picked" v-bind="{ view, words, by, selected, check, tell }" @select="select" @open="reveal" />
            <Timeline v-if="tab === 'queue' && (view.places.length || view.forecast)" :view="view" :words="words" :now="clock" :at="at" @select="select" @play="play" @stop="stop" />
          </Page>
        </Foreseen>
      </main>
      <Chosen v-if="view && many && !mode && !creating" v-model:width="width" v-bind="{ words, tell }" :key="`${hidden || narrow}`" :rows="chosenRows" :bar="hidden || narrow" @done="picked = []" @start="startOf" />
      <Branch v-else-if="view && floor && !hidden && !mode && !creating" v-model:width="width" v-bind="{ view, words, selected }" :floor="floor" @select="select" @hide="floor = undefined" />
      <Fixes v-else-if="view && boarded && !opened && !hidden && !mode && !creating" v-model:width="width" v-bind="{ view, words, fixing }" @hide="toggle" />
      <LandPanel
        v-else-if="view && landing && !hidden && !mode && !creating"
        :key="`${path} ${landing.id}`"
        v-model:width="width"
        v-bind="{ words, core, path, tell, arrive }"
        :land="landing"
        :road="view.road"
        :shown="changed"
        @hide="toggle"
        @changes="openSheet"
      />
      <Inspector
        v-else-if="view && card && !hidden && !mode && !creating"
        :key="path"
        v-model:width="width"
        v-bind="{ card, view, words, arrive, tell, copy, core, path }"
        :shown="changed"
        @changes="openSheet"
        @popout="(from) => windowed(card!.id, from)"
        :system="core.system"
        @hide="boarded ? (opened = false) : toggle()"
      />
    </div>
    <Changes
      v-if="sheet"
      :key="`${path} ${sheet.issue}`"
      v-bind="{ core, words, path }"
      :shown="changed"
      :title="sheetTitle"
      :land="sheetLand"
      :first="sheet.first"
      :from="sheet.from"
      @close="sheet = undefined"
    />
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

.agent-view {
  display: flex;
  flex: 1;
  gap: 8px;
  min-height: 0;
  margin: 11px 8px 8px 0;
  padding-left: 8px;
}

.agent-view.full {
  margin: 0;
  padding: 0;
}

.column {
  display: flex;
  flex: none;
  flex-direction: column;
  width: 272px;
  min-height: 0;
  padding-bottom: 8px;
}

@media (max-width: 1100px) {
  .column {
    width: 220px;
  }
}

.popped {
  background: var(--page);
}

.titlebar {
  flex: none;
  padding: 0 12px 0 79px;
  overflow: hidden;
  font-weight: 600;
  line-height: 40px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.trouble {
  padding: 4px 16px;
  color: var(--you-text);
}
</style>
