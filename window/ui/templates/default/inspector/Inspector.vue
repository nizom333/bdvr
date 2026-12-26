<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef, watch } from 'vue'
import type { Card, Core, Demand, View } from '../../../core'
import type { Shown } from '../read/review'
import { slide } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import About from './About.vue'
import Edge from './Edge.vue'
import Facts from './Facts.vue'
import Feed from './Feed.vue'
import Files from './Files.vue'
import Mode from './Mode.vue'
import Question from './Question.vue'
import Session from './Session.vue'
import Steps from './Steps.vue'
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
const emit = defineEmits<{ hide: []; changes: [from: DOMRect, file?: string] }>()

const root = useTemplateRef('root')
const opened = ref(false)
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

const row = computed(() => props.view.queue.find((r) => r.id === props.card.id))
const steps = computed(() => row.value?.steps ?? [])
/** Где задача и эпик после неё встанут: у каждого такого шага свой знак. */
const stops = computed(() => [...(row.value?.stops ?? []), ...props.view.road.stops])
const rule = computed(() => (props.card.stop ? 'chosen' : props.card.risky && props.view.road.stops.includes('base') ? 'risky' : 'auto'))
const at = computed(() => steps.value.findIndex((s) => s.state === 'now' || s.state === 'you'))
// Очередь есть, а вести её некому: карточка задачи из этой очереди говорит, чем продолжить.
// С вопросом наверху остальное сжимается: ответ и лента должны быть на виду.
const asking = computed(() => !!props.card.ask && !sent.value)
const resume = computed(() => (props.card.step !== null || props.card.ask ? props.view.resume : null))

const mode = (stop: boolean) => run(() => props.tell({ do: 'mode', issues: [props.card.id], stop }))

onMounted(() => {
  opened.value = true
  if (props.arrive) slide(root.value!)
})
</script>

<template>
  <aside ref="root" class="card" :aria-label="words.inspector">
    <Edge v-model="width" :label="words.resize" />
    <header>
      <p class="number">
        {{ words.cardTask(card.number) }}<template v-if="card.complexity">, {{ words.levels[card.complexity] }}</template>
      </p>
      <span class="signs">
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
    <Question v-if="card.ask && asking" :card="card" :ask="card.ask" :words="words" :running="view.running" :fresh="opened" :tell="tell" @sent="answered = question ?? undefined" v-bind="{ shown, core, path }" @changes="(from, file) => emit('changes', from, file)" />
    <p v-if="sent" class="note" role="status"><Icon name="done" />{{ words.sent }}</p>
    <p v-if="resume && card.sent" class="note">{{ words.keptAnswer }}</p>
    <Session :issue="card.id" :session="card.session" :resume="resume" :words="words" :copy="copy" />
    <Mode v-if="card.mark !== 'done'" :stop="card.stop" :rule="rule" :words="words" :trouble="trouble" @pick="mode" />
    <Steps v-if="steps.length" :steps="steps" :program="card.program" :stop="card.stop" :stops="stops" :words="words" :busy="busy" :short="asking" @toggle="mode(!card.stop)" />
    <About v-if="!card.started" :card="card" :words="words" />
    <Facts v-if="!asking" :card="card" :words="words" :tell="tell" />
    <Files v-if="card.changes?.files.length" :changes="card.changes" :words="words" :open="files" @toggle="files = !files" />
    <Feed v-if="card.events.length" :events="card.events" :words="words" />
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
