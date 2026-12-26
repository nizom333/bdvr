<script setup lang="ts">
import { computed, inject } from 'vue'
import { minutes, type Ask, type Card, type Demand } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'
import { now } from '../now'
import Icon from '../Icon.vue'
import Tile from '../parts/Tile.vue'
import { Answered } from '../session/inject'
import Reply from './Reply.vue'
import { useTell } from './tell'

/** План до кода: пункты, согласие на него и замечание словами. */
const props = defineProps<{ card: Card; ask: Ask; words: Words; tell: (what: Demand) => Promise<void> }>()
const emit = defineEmits<{ sent: [] }>()

const { busy, trouble, tell } = useTell(props.words)
// Номера ставит список, свои из текста сняты.
const steps = computed(() => props.ask.details.split('\n').map((line) => line.replace(/^\s*\d+[.)]\s*/, '')).filter(Boolean))

// Принятое второй раз не шлётся: ни отсюда, ни из терминала.
const told = inject(Answered, () => new Set<string>(), true)
async function send(what: Demand) {
  const asked = `${props.card.id} ${props.ask.since} ${props.ask.title}`
  if (props.card.cached || told.has(asked) || !(await tell(() => props.tell(what)))) return
  told.add(asked)
  emit('sent')
}
const answer = (text: string) => send({ do: 'answer', issue: props.card.id, text })
const go = () => send({ do: 'retry', issue: props.card.id, since: props.ask.since! })
const never = () => tell(() => props.tell({ do: 'mode', issues: [props.card.id], mode: 'auto' }))
</script>

<template>
  <section class="you">
    <div class="head">
      <Tile size="large" tone="ink" name="todo" />
      <p>
        <strong>{{ words.plan.head }}</strong>
        <span v-if="card.time_here">{{ words.waitsFor(words.minutes(minutes(card.time_here, now))) }}</span>
      </p>
    </div>
    <h3>{{ words.plan.title }}</h3>
    <p>{{ words.plan.about }}</p>
    <ol>
      <li v-for="(step, i) in steps" :key="i"><span aria-hidden="true">{{ i + 1 }}</span>{{ step }}</li>
    </ol>
    <Reply :key="`${ask.since}`" :ask="ask" :words="words" :busy="busy" :choices="[]" :answer="answer" :hint="words.plan.change" />
    <button v-if="ask.retry && ask.since" type="button" class="go" :disabled="busy" @pointerdown="press" @click="go">
      <template v-if="busy">{{ words.sending }}</template>
      <template v-else><Icon name="code" />{{ words.plan.go }}</template>
    </button>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
    <button type="button" class="link" :disabled="busy" @click="never">{{ words.plan.never }}</button>
  </section>
</template>

<style scoped src="./you.css"></style>

<style scoped>
.you {
  background: var(--you);
  color: var(--you-on);
}

h3 {
  margin: 0;
  font-size: 17px;
  line-height: 22px;
}

ol {
  display: grid;
  gap: 6px;
  max-height: 220px;
  margin: 0;
  padding: 10px 12px;
  overflow: auto;
  border-radius: 10px;
  background: var(--page);
  color: var(--text);
  list-style: none;
  user-select: text;
  -webkit-user-select: text;
}

li {
  display: grid;
  grid-template-columns: 18px 1fr;
  line-height: 18px;
}

li span {
  color: var(--text-dim);
}

.go {
  background: var(--program);
  color: var(--program-on);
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
</style>
