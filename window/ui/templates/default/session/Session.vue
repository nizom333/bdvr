<script setup lang="ts">
import { computed, inject, nextTick, onBeforeUnmount, onMounted, useTemplateRef, watch } from 'vue'
import type { Card, Core, View } from '../../../core'
import { slide, stretch } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { useTell } from '../inspector/tell'
import Head from './Head.vue'
import { Answered } from './inject'
import Line from './Line.vue'
import Terminal from './Terminal.vue'

const props = defineProps<{ card: Card | null; view: View; words: Words; core: Core; path: string; mode: 'split' | 'full' | 'window' }>()
defineEmits<{ popout: []; popin: []; full: [on: boolean]; close: [] }>()

const { busy, trouble, tell } = useTell(props.words)
const terminal = useTemplateRef('terminal')
const root = useTemplateRef('root')
const told = inject(Answered, () => new Set<string>(), true)
const ask = computed(() => (props.card?.ask?.answers ? props.card.ask : null))
const key = computed(() => `${props.card?.id} ${ask.value?.since} ${ask.value?.title}`)
const sent = computed(() => !!ask.value && (!!props.card?.sent || told.has(key.value)))

watch(() => props.card?.id, () => (trouble.value = ''))

const copy = () => tell(() => props.core.copy(props.path, props.card!.session))
/** Ответ на вопрос — то же поручение, что из карточки. */
async function answer(text: string) {
  const asked = key.value
  if (sent.value || busy.value || props.card?.cached) return
  if (await tell(() => props.core.act(props.path, { do: 'answer', issue: props.card!.id, text }))) told.add(asked)
}
const option = (text: string) => (/^[1-9]$/.test(text) ? ask.value?.options[Number(text) - 1] : undefined)
const say = (text: string) => (ask.value ? void answer(option(text) ?? text) : terminal.value?.say(text))
function digit(e: KeyboardEvent) {
  if (e.metaKey || e.ctrlKey || e.altKey || e.repeat) return
  if (e.target instanceof Element && e.target.closest('input, textarea, .tty')) return
  const chosen = option(e.key)
  if (chosen !== undefined) void answer(chosen)
}

onMounted(() => {
  window.addEventListener('keydown', digit)
  if (props.mode === 'split') slide(root.value!)
})
onBeforeUnmount(() => window.removeEventListener('keydown', digit))
// Растёт из того места, где стоял, и туда же возвращается.
watch(
  () => props.mode,
  () => {
    const from = root.value!.getBoundingClientRect()
    void nextTick(() => stretch(root.value!, from))
  },
)
</script>

<template>
  <section ref="root" class="agent" :class="mode" :aria-label="words.session.screen">
    <template v-if="card">
      <Head v-bind="{ card, words, mode, copy }" @popout="$emit('popout')" @popin="$emit('popin')" @full="(on) => $emit('full', on)" @close="$emit('close')" />
      <p v-if="ask && !sent" class="banner"><Icon name="ask" />{{ view.running ? words.session.asks : words.session.asksStopped }}</p>
      <p v-if="sent" class="banner" role="status"><Icon name="done" />{{ words.sent }}</p>
      <p v-if="trouble" class="banner" role="alert">{{ trouble }}</p>
    </template>
    <div class="dark">
      <template v-if="card?.session">
        <Terminal :key="card.session" ref="terminal" :core="core" :path="path" :session="card.session" :words="words" />
        <Line :key="card.id" :label="ask ? words.session.answer : words.session.write" :disabled="sent || busy || !!card.pending || (!!ask && !!card.cached)" @say="say" />
      </template>
      <p v-else-if="card && !card.pending" class="none">{{ words.session.none }}</p>
    </div>
    <p v-if="card?.session" class="foot">
      <Icon name="model" />
      <span>{{ ask && !sent ? words.session.kept : words.session.goes }}</span>
      <code>claude attach {{ card.session.slice(0, 8) }}</code>
    </p>
  </section>
</template>

<style scoped>
.agent {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--panel);
}

.split {
  border-radius: 13px;
  box-shadow: var(--shadow-small);
}

.window {
  background: var(--page);
}

.banner {
  display: flex;
  align-items: center;
  gap: 9px;
  margin: 0 6px 6px;
  padding: 6px 11px;
  border-radius: var(--radius);
  background: var(--you-soft);
  color: var(--you-text);
  font-weight: 500;
}

.banner svg {
  width: 14px;
  height: 14px;
}

.dark {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  margin: 0 6px;
  border-radius: 9px;
  background: var(--tty);
  color: var(--tty-text);
}

.none {
  margin: auto;
  color: var(--tty-dim);
}

.foot {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  min-height: 36px;
  padding: 0 12px 0 6px;
}

.foot svg {
  width: 12px;
  height: 12px;
  margin-left: 6px;
}

.foot span {
  flex: 1;
}

code {
  color: var(--text-dim);
  font: 12px var(--mono);
  user-select: text;
  -webkit-user-select: text;
}
</style>
