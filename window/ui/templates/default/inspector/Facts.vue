<script setup lang="ts">
import { computed } from 'vue'
import type { Card, Demand } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Bar from '../parts/Bar.vue'
import Choice from '../parts/Choice.vue'
import { useTell } from './tell'

/** Ветка, модель и токены. */
const props = defineProps<{ card: Card; words: Words; tell: (what: Demand) => Promise<void> }>()
const { busy, trouble, tell } = useTell(props.words)

// Те же слова принимает `Act::Model`.
const MODELS = ['haiku', 'sonnet', 'opus', 'fable']
const EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max']
const options = MODELS.flatMap((model) => EFFORTS.map((effort) => ({ value: `${model} ${effort}`, label: `${model}, ${effort}` })))

const planned = computed(() => [props.card.planned.model, props.card.planned.effort].filter(Boolean).join(', '))
const chosen = computed(() => `${props.card.planned.model} ${props.card.planned.effort}`)
const millions = (tokens: number) => new Intl.NumberFormat(props.words.locale, { maximumFractionDigits: 1 }).format(tokens / 1e6)
const parts = computed(() => {
  const { spent, cap } = props.card.tokens ?? { spent: 0, cap: 0 }
  return [
    { tone: 'agent' as const, size: Math.min(spent, cap) },
    { tone: 'track' as const, size: Math.max(cap - spent, 0) },
  ]
})

function pick(value: string) {
  const [model = '', effort = ''] = value.split(' ')
  tell(() => props.tell({ do: 'model', issue: props.card.id, model, effort }))
}
const copy = () => tell(() => navigator.clipboard.writeText(props.card.changes!.branch))
</script>

<template>
  <section>
    <p v-if="card.changes" class="branch">
      <Icon name="branch" />
      <code>{{ card.changes.branch }}</code>
      <button type="button" :aria-label="words.copyBranch" @click="copy"><Icon name="copy" /></button>
    </p>
    <p class="row">
      <Icon name="model" />
      <span class="name">{{ words.model }}</span>
      <span v-if="card.started">{{ card.model ?? (planned || words.bySettings) }}</span>
      <Choice v-else :value="chosen" :options="options" :label="words.model" @pick="pick">
        {{ planned || words.bySettings }}<Icon class="chevrons" name="chevrons" />
      </Choice>
    </p>
    <template v-if="card.tokens">
      <p class="row">
        <Icon name="gauge" />
        <span class="name">{{ words.tokens }}</span>
        <span>{{ words.spent(millions(card.tokens.spent), millions(card.tokens.cap)) }}</span>
      </p>
      <Bar :parts="parts" />
    </template>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
    <span v-if="busy" class="name" role="status">{{ words.sending }}</span>
  </section>
</template>

<style scoped>
section {
  display: grid;
  gap: 6px;
}

p {
  display: flex;
  align-items: center;
  gap: 8px;
}

.row {
  min-height: 24px;
}

.name {
  flex: 1;
}

p svg {
  width: 14px;
  height: 14px;
  color: var(--text-dim);
}

.chevrons {
  width: 11px;
  height: 11px;
}

.branch {
  padding: 4px 8px;
  border-radius: var(--radius);
  background: var(--panel-strong);
}

code {
  flex: 1;
  min-width: 0;
  font-family: ui-monospace, Menlo, Consolas, monospace;
  font-size: 12px;
  user-select: text;
  -webkit-user-select: text;
}

button {
  display: flex;
  padding: 2px;
  border: 0;
  border-radius: 4px;
  background: none;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
