<script setup lang="ts">
import { computed, onMounted, onUpdated, ref, useTemplateRef, watch } from 'vue'
import type { Card, Core, Demand, View, Mode as Way } from '../../../core'
import type { Shown } from '../read/review'
import { slide } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import About from './About.vue'
import Edge from './Edge.vue'
import Facts from './Facts.vue'
import Feed from './Feed.vue'
import Files from './Files.vue'
import Mine from './Mine.vue'
import Mode from './Mode.vue'
import Plan from './Plan.vue'
import Question from './Question.vue'
import Session from './Session.vue'
import Steps from './Steps.vue'
import { toggled } from './modes'
import { useRoad } from './road'
import { useTell } from './tell'

/** `arrive` — инспектора на экране не было: тогда он въезжает. */
const props = defineProps<{
  card: Card
  view: View
  words: Words
  shown: Shown
  core: Core
  path: string
  arrive: boolean
  tell: (what: Demand) => Promise<void>
  copy: (session: string | null) => Promise<void>
}>()
const width = defineModel<number>('width', { required: true })
const emit = defineEmits<{ hide: []; changes: [from: DOMRect, file?: string]; popout: [from: Element] }>()

const root = useTemplateRef('root')
/** Чья карточка уже показана целиком. Не `ref`: отрисовке нужно то, что было на экране до неё. */
let shownFull: string | undefined
const files = ref(false)
const { busy, trouble, tell: run } = useTell(props.words)

/** Тот же заголовок, спрошенный заново, — уже другой вопрос. */
const question = computed(() => props.card.ask && `${props.card.ask.since} ${props.card.ask.title}`)
/** Вопрос, на который отсюда уже ответили: пока снимок с доски не дошёл, об этом знает только страница. */
const answered = ref<string>()
const sent = computed(() => props.card.sent || (answered.value !== undefined && (!question.value || question.value === answered.value)))
watch(question, (now) => {
  if (now && now !== answered.value) answered.value = undefined
})

// Панель одна на все задачи: набранное и открытое у прежней к новой не переходит.
watch(
  () => props.card.id,
  () => {
    files.value = false
    answered.value = undefined
    trouble.value = ''
    if (root.value) root.value.scrollTop = 0
  },
)

const { row, steps, stops, rule, at } = useRoad(() => props.card, () => props.view)
// Очередь есть, а вести её некому: карточка задачи из этой очереди говорит, чем продолжить.
// С вопросом наверху остальное сжимается: ответ и лента должны быть на виду.
const asking = computed(() => !!props.card.ask && !sent.value)
const resume = computed(() => (props.card.step !== null || props.card.ask ? props.view.resume : null))

const mode = (mode: Way | 'rule') => run(() => props.tell({ do: 'mode', issues: [props.card.id], mode }))

const remember = () => (shownFull = props.card.pending ? undefined : props.card.id)
onMounted(() => {
  remember()
  if (props.arrive) slide(root.value!)
})
onUpdated(remember)
</script>

<template>
  <aside ref="root" class="card" :aria-label="words.inspector">
    <Edge v-model="width" :label="words.resize" />
    <template v-for="id in [card.id]" :key="id">
      <header>
        <p class="number">
          {{ words.cardTask(card.number) }}<template v-if="card.complexity">, {{ words.levels[card.complexity] }}</template>
        </p>
        <span class="signs">
          <button type="button" class="popout" :aria-label="words.session.popout" @click="emit('popout', $event.currentTarget as Element)"><Icon name="window" /></button>
          <span v-if="card.risky" role="img" :aria-label="words.risk"><Icon name="money" /></span>
          <span v-if="card.complexity" role="img" :aria-label="words.levels[card.complexity]"><Icon :name="card.complexity" /></span>
        </span>
        <button type="button" class="hide" :aria-label="words.hide" @click="emit('hide')"><Icon name="inspector" /></button>
        <h2>{{ card.title }}</h2>
      </header>
      <p v-if="!asking" class="status">
        <span>{{ card.words }}</span>
        <span v-if="at >= 0">{{ words.stepN(at + 1, steps.length) }}</span>
      </p>
      <Plan v-if="card.ask?.kind === 'plan' && asking" :key="`${card.ask.since}`" :card="card" :ask="card.ask" :words="words" :tell="tell" @sent="answered = question ?? undefined" />
      <Question v-else-if="card.ask && asking" :card="card" :ask="card.ask" :words="words" :running="view.running" :fresh="shownFull === card.id" :tell="tell" @sent="answered = question ?? undefined" v-bind="{ shown, core, path }" @changes="(from, file) => emit('changes', from, file)" />
      <Mine v-if="row?.mine" :key="card.id" :issue="card.id" :mine="row.mine" :path="path" :words="words" :tell="tell" />
      <p v-if="sent" class="note" role="status"><Icon name="done" />{{ words.sent }}</p>
      <p v-if="resume && card.sent" class="note">{{ words.keptAnswer }}</p>
      <Session :issue="card.id" :session="card.session" :resume="resume" :words="words" :copy="copy" />
      <Mode v-if="card.mark !== 'done'" :card="card" :rule="rule" :words="words" :trouble="trouble" @pick="mode" />
      <Steps v-if="steps.length" :steps="steps" :program="card.program" :stop="card.stop" :stops="stops" :words="words" :busy="busy" :short="asking" @toggle="mode(toggled(card, view.always))" />
      <About v-if="!card.started && !card.pending" :card="card" :words="words" />
      <Facts v-if="!asking && !card.pending" :card="card" :words="words" :tell="tell" />
      <Files v-if="card.changes?.files.length" :changes="card.changes" :words="words" :open="files" @toggle="files = !files" />
      <Feed v-if="card.events.length" :events="card.events" :words="words" />
    </template>
  </aside>
</template>

<style scoped src="./panel.css"></style>

<style scoped>
.card > :deep(:not(.you, .edge, header, .status)) {
  margin-inline: 5px;
}

/* Высоты образца: название на y 68, карточка вопроса на y 97 и шире остального. */
.card > header {
  margin-bottom: -4px;
}

.signs {
  display: flex;
  gap: 5px;
  color: var(--text-dim);
}

.popout {
  display: grid;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: none;
  color: inherit;
}

.popout:focus-visible {
  outline: 2px solid var(--text-dim);
}

.signs svg {
  display: block;
  width: 14px;
  height: 14px;
}

.number,
.status {
  color: var(--text-dim);
}

.status {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  padding: 0 5px;
}

.note {
  display: flex;
  align-items: center;
  gap: 8px;
}

.note {
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--panel-strong);
  font-weight: 500;
}
</style>
