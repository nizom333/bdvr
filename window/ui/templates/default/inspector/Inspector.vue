<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef, watch } from 'vue'
import type { Card, Core, Demand, View } from '../../../core'
import { slide } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Choice from '../parts/Choice.vue'
import Edge from './Edge.vue'
import Facts from './Facts.vue'
import Feed from './Feed.vue'
import Files from './Files.vue'
import Question from './Question.vue'
import Session from './Session.vue'
import Steps from './Steps.vue'
import { useTell } from './tell'

/** `arrive` — инспектора на экране не было: тогда он въезжает. */
const props = defineProps<{
  card: Card
  view: View
  words: Words
  system: Core['system']
  arrive: boolean
  tell: (what: Demand) => Promise<void>
  copy: (session: string | null) => Promise<void>
}>()
const width = defineModel<number>('width', { required: true })
const emit = defineEmits<{ hide: [] }>()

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

const steps = computed(() => props.view.queue.find((r) => r.id === props.card.id)?.steps ?? [])
const at = computed(() => steps.value.findIndex((s) => s.state === 'now' || s.state === 'you'))
// Очередь есть, а вести её некому: карточка задачи из этой очереди говорит, чем продолжить.
// С вопросом наверху остальное сжимается: ответ и лента должны быть на виду.
const asking = computed(() => !!props.card.ask && !sent.value)
const resume = computed(() => (props.card.step !== null || props.card.ask ? props.view.resume : null))
const modes = computed(() => (['auto', 'stop'] as const).map((value) => ({ value, label: props.words.modes[value] })))

const mode = (value: string) => run(() => props.tell({ do: 'mode', issue: props.card.id, stop: value === 'stop' }))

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
      <button type="button" class="hide" :aria-label="words.hide" @click="emit('hide')"><Icon name="inspector" /></button>
      <h2>{{ card.title }}</h2>
    </header>
    <p v-if="!asking" class="status">
      <span>{{ card.words }}</span>
      <span v-if="at >= 0">{{ words.stepN(at + 1, steps.length) }}</span>
    </p>
    <Question v-if="card.ask && asking" :card="card" :ask="card.ask" :words="words" :running="view.running" :fresh="opened" :tell="tell" @sent="answered = question ?? undefined" @changes="files = true" />
    <p v-if="sent" class="note" role="status"><Icon name="done" />{{ words.sent }}</p>
    <p v-if="resume && card.sent" class="note">{{ words.keptAnswer }}</p>
    <Session :session="card.session" :resume="resume" :system="system" :words="words" :tell="tell" :copy="copy" />
    <template v-if="card.mark !== 'done'">
      <p class="mode">
        <Icon :name="card.stop ? 'stop' : 'auto'" />
        <strong>{{ words.mode }}</strong>
        <Choice :value="card.stop ? 'stop' : 'auto'" :options="modes" :label="words.mode" @pick="mode" />
      </p>
      <p v-if="trouble" role="alert">{{ trouble }}</p>
    </template>
    <Steps v-if="steps.length" :steps="steps" :program="card.program" :stop="card.stop" :words="words" :busy="busy" :short="asking" @toggle="mode(card.stop ? 'auto' : 'stop')" />
    <Facts v-if="!asking" :card="card" :words="words" :tell="tell" />
    <Files v-if="card.changes?.files.length" :changes="card.changes" :words="words" :open="files" @toggle="files = !files" />
    <Feed v-if="card.events.length" :events="card.events" :words="words" />
  </aside>
</template>

<style scoped>
aside {
  position: relative;
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 11px;
  margin: 8px 8px 8px 0;
  padding: 11px 9px 9px;
  border-radius: 13px;
  background: var(--panel);
  overflow: hidden auto;
  overflow-wrap: anywhere;
}

/* Дети не сжимаются: не поместившееся уходит в прокрутку. */
aside > :deep(*) {
  flex-shrink: 0;
}

header {
  display: grid;
  grid-template-columns: 1fr auto;
  align-items: center;
  padding: 0 5px;
}

.number,
.status {
  color: var(--text-dim);
}

.hide {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border: 0;
  border-radius: 6px;
  background: none;
  color: var(--text-dim);
}

h2 {
  grid-column: 1 / -1;
  margin: 0;
  font-size: 17px;
  line-height: 22px;
}

.status {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  padding: 0 5px;
}

.note,
.mode {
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

.mode strong {
  flex: 1;
}

.hide:focus-visible {
  outline: 2px solid var(--text-dim);
}

/* Узкому окну инспектор не отнимает место, а ложится поверх списка. */
@media (max-width: 1184px) {
  aside {
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 2;
    box-shadow: var(--shadow);
  }
}
</style>
