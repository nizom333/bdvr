<script setup lang="ts">
import { computed } from 'vue'
import { minutes, type Card, type View } from '../../core'
import type { Words } from '../../words'
import Command from './Command.vue'
import Feed from './Feed.vue'
import Need from './Need.vue'
import { now } from './now'
import { sign } from './sign'
import Steps from './Steps.vue'

const { card, view, words } = defineProps<{
  card: Card
  view: View
  words: Words
  send: (issue: string, text: string) => Promise<void>
  copy: (session: string | null) => Promise<void>
}>()

const look = computed(() => sign(card))
const facts = computed(() =>
  [
    [words.model, card.model],
    [words.time, card.time && words.minutes(minutes(card.time, now.value))],
    [words.tokens, card.tokens],
  ].filter(([, value]) => value),
)
</script>

<template>
  <aside class="card">
    <header>
      <p class="dim">{{ words.cardTask(card.number) }}<template v-if="card.complexity">, {{ words.levels[card.complexity] }}</template></p>
      <h2 :title="card.id">{{ card.title }}</h2>
      <p class="said" :class="look.tone">
        {{ card.words }}<template v-if="card.step !== null && card.step < 4"> · {{ words.stepOf(card.step + 1) }}</template>
      </p>
    </header>
    <Need :card="card" :view="view" :words="words" :send="send" :copy="copy" />
    <Command v-if="card.session" :label="words.copyCommand" :words="words" :copy="() => copy(card.session)" />
    <Steps v-if="card.step !== null" :step="card.step" :minutes="card.time_here && minutes(card.time_here, now)" :tone="look.tone" :words="words" />
    <dl v-if="facts.length">
      <template v-for="[name, value] in facts" :key="name ?? ''">
        <dt>{{ name }}</dt>
        <dd>{{ value }}</dd>
      </template>
    </dl>
    <Feed v-if="card.events.length" class="feed" :events="card.events" :words="words" />
  </aside>
</template>

<style scoped>
.card {
  display: flex;
  flex-direction: column;
  flex: none;
  gap: 16px;
  width: 328px;
  margin: 8px 8px 8px 0;
  padding: 12px;
  overflow: hidden auto;
  border-radius: 12px;
  background: var(--panel);
}

/* Дети не сжимаются: лишнее прокручивается. */
.card > * {
  flex: none;
}

h2 {
  margin: 0;
  font-size: 14px;
  line-height: 20px;
}

.dim,
.said,
dt {
  color: var(--text-dim);
}

.said,
.dim {
  font-size: var(--small);
}

.said.you {
  color: var(--you-text);
  font-weight: 500;
}

dl {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 4px 12px;
  margin: 0;
}

dd {
  margin: 0;
  text-align: right;
}

.feed {
  margin-top: auto;
}

@media (max-width: 1100px) {
  .card {
    width: 264px;
  }
}
</style>
