<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { minutes, type Ask, type Card, type Core, type Demand } from '../../../core'
import { unfold } from '../../../motion'
import type { Words } from '../../../words'
import Tile from '../parts/Tile.vue'
import Held from '../read/Held.vue'
import type { Shown } from '../read/review'
import { now } from '../now'
import { Answered } from '../session/inject'
import { choicesOf } from './choices'
import Reply from './Reply.vue'
import { useTell } from './tell'

/** `fresh` — вопрос появился при открытом окне: только тогда карточка раскрывается движением. */
const props = defineProps<{ card: Card; ask: Ask; words: Words; running: boolean; fresh: boolean; tell: (what: Demand) => Promise<void>; shown: Shown; core: Core; path: string }>()
const emit = defineEmits<{ sent: []; changes: [from: DOMRect, file?: string] }>()

const { busy, trouble, tell } = useTell(props.words)
const report = ref(false)
const root = useTemplateRef('root')
const title = computed(() => {
  if (props.ask.kind === 'held') return props.words.held[props.ask.before ?? 'merge']
  if (props.ask.kind === 'check') return props.words.checkFails
  if (props.ask.kind === 'consent') return props.words.needsConsent
  return props.ask.answers ? props.words.asks : props.words.needsYou
})

const key = () => `${props.card.id} ${props.ask.since} ${props.ask.title}`
// Принятое второй раз не шлётся: ни отсюда, ни из терминала.
const told = inject(Answered, () => new Set<string>(), true)

async function send(what: Demand) {
  const asked = key()
  if (props.card.cached || told.has(asked) || !(await tell(() => props.tell(what)))) return
  told.add(asked)
  emit('sent')
}
const answer = (text: string) => send({ do: 'answer', issue: props.card.id, text })
const retry = () => send({ do: 'retry', issue: props.card.id, since: props.ask.since! })
const land = () => send({ do: 'land', issue: props.card.id, tip: props.shown.review!.tip, since: props.ask.since })
// Обе неудачи проверки выглядят одинаково, а кнопки у них разные: «ещё раз» не должно значить «согласен».
const failed = computed(() => props.ask.kind === 'check' || props.ask.kind === 'consent')
const choices = computed(() => choicesOf(props.ask, props.card.id, props.words, send))
const auto = () => tell(() => props.tell({ do: 'auto', on: !props.ask.auto }))

/** Цифра выбирает вариант, пока человек не пишет свой ответ. */
function digit(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey || e.repeat || busy.value) return
  if (e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLInputElement) return
  const choice = /^[1-9]$/.test(e.key) ? choices.value[Number(e.key) - 1] : undefined
  if (choice && !choice.off) choice.pick()
}

onMounted(() => {
  window.addEventListener('keydown', digit)
  if (props.fresh) unfold(root.value!)
})
onBeforeUnmount(() => window.removeEventListener('keydown', digit))
watch(key, () => {
    report.value = false
    trouble.value = ''
    nextTick(() => unfold(root.value!))
})
</script>

<template>
  <section ref="root" class="you">
    <div class="head">
      <Tile size="large" tone="ink" :name="failed ? 'fail' : ask.kind === 'held' ? 'stop' : 'ask'" />
      <p>
        <strong>{{ title }}</strong>
        <span v-if="card.time_here">{{ words.waitsFor(words.minutes(minutes(card.time_here, now))) }}</span>
      </p>
    </div>
    <h3>{{ ask.title }}</h3>
    <p v-if="ask.details || card.report" class="details">
      {{ ask.details }}
      <button v-if="card.report" type="button" class="link" :aria-expanded="report" @click="report = !report">{{ words.done_ }}</button>
    </p>
    <p v-if="report && card.report" class="details">{{ card.report }}</p>
    <Held v-if="ask.kind === 'held'" :issue="card.id" :allowed="ask.retry" :before="ask.before ?? 'merge'" v-bind="{ path, busy, shown, words, core }" @land="land" @changes="(from, file) => emit('changes', from, file)">
      <Reply :key="`${ask.since} ${ask.title}`" :ask="ask" :words="words" :busy="busy" :choices="choices" :answer="answer" />
    </Held>
    <Reply v-else :key="`${ask.since} ${ask.title}`" :ask="ask" :words="words" :busy="busy" :choices="choices" :answer="answer" />
    <button v-if="failed && ask.retry" type="button" class="see" :disabled="busy" @click="retry">
      {{ busy ? words.sending : ask.kind === 'consent' ? words.agree : words.again }}
    </button>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
    <p v-if="running || ask.auto !== null" class="foot">
      <template v-if="running">{{ failed ? words.othersGo : words.others }}</template>
      <button v-if="ask.kind === 'question' && ask.answers" type="button" class="link" :disabled="busy" @click="answer(words.decideText)">{{ words.decide }}</button>
      <button v-if="ask.auto !== null" type="button" class="link" :aria-pressed="ask.auto" :disabled="busy" @click="auto">
        {{ ask.auto ? words.autoStrongerOn : words.autoStronger }}
      </button>
    </p>
  </section>
</template>

<style scoped>
.you {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px 11px;
  border-radius: 12px;
  background: var(--you);
  color: var(--you-on);
}

.head {
  display: flex;
  align-items: center;
  gap: 9px;
}

.head p {
  display: grid;
  line-height: 16px;
}

.head span,
.foot {
  font-size: var(--small);
  line-height: 15px;
}

h3 {
  margin: 0;
  font-size: 17px;
  line-height: 22px;
}

h3,
.details {
  user-select: text;
  -webkit-user-select: text;
}

h3 {
  white-space: pre-line;
}

/* Длинное объяснение не уводит поле ответа за край. */
.details {
  max-height: 160px;
  overflow: auto;
}

.see {
  min-height: 32px;
  border: 0;
  border-radius: var(--radius);
  background: var(--page);
  color: var(--text);
  font: inherit;
  font-weight: 500;
}

.link {
  align-self: start;
  padding: 0;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 500;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.foot .link {
  display: block;
}

button:disabled {
  opacity: 0.6;
}

button:focus-visible {
  outline: 2px solid var(--you-on);
}
</style>
