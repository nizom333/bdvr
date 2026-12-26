<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Card, Core, Demand, View, Mode as Way } from '../../../core'
import type { Words } from '../../../words'
import Facts from '../inspector/Facts.vue'
import Feed from '../inspector/Feed.vue'
import Files from '../inspector/Files.vue'
import Mode from '../inspector/Mode.vue'
import { toggled } from '../inspector/modes'
import { useRoad } from '../inspector/road'
import Session from '../inspector/Session.vue'
import Steps from '../inspector/Steps.vue'
import { useTell } from '../inspector/tell'

/** Правая часть окна задачи: те же блоки, что в инспекторе. */
const props = defineProps<{ card: Card; view: View; words: Words; core: Core; path: string }>()
const { busy, trouble, tell: run } = useTell(props.words)
const { steps, stops, rule, at } = useRoad(() => props.card, () => props.view)
const files = ref(false)

const tell = (what: Demand) => props.core.act(props.path, what)
const copy = (session: string | null) => props.core.copy(props.path, session)
const mode = (mode: Way | 'rule') => run(() => tell({ do: 'mode', issues: [props.card.id], mode }))
const resume = computed(() => (props.card.step !== null || props.card.ask ? props.view.resume : null))
</script>

<template>
  <aside>
    <p class="status">
      <i :class="card.mark" aria-hidden="true"></i>
      <span class="said">{{ card.words }}</span>
      <span v-if="at >= 0" class="step">{{ words.stepN(at + 1, steps.length) }}</span>
    </p>
    <Session :issue="card.id" :session="card.session" :resume="resume" :words="words" :copy="copy" />
    <Mode v-if="card.mark !== 'done'" :card="card" :rule="rule" :words="words" :trouble="trouble" @pick="mode" />
    <Steps v-if="steps.length" :steps="steps" :program="card.program" :stop="card.stop" :stops="stops" :words="words" :busy="busy" :short="false" @toggle="mode(toggled(card, view.always))" />
    <Facts v-if="!card.pending" :card="card" :words="words" :tell="tell" />
    <Files v-if="card.changes?.files.length" :changes="card.changes" :words="words" :open="files" @toggle="files = !files" />
    <Feed v-if="card.events.length" :events="card.events" :words="words" />
  </aside>
</template>

<style scoped>
aside {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 11px;
  width: 300px;
  padding: 13px 14px 9px;
  border-radius: 13px;
  background: var(--panel);
  overflow: hidden auto;
  overflow-wrap: anywhere;
}

/* Дети не сжимаются: не поместившееся уходит в прокрутку. */
aside > :deep(*) {
  flex-shrink: 0;
}

/* В узкой колонке кнопки сессии стоят друг под другом, во всю ширину. */
aside :deep(.buttons) {
  flex-direction: column;
}

.status {
  display: flex;
  align-items: center;
  gap: 8px;
}

.status i {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
  background: var(--program);
}

.status .works {
  background: var(--agent);
}

.status .yours {
  background: var(--you);
}

.said {
  flex: 1;
}

.step {
  color: var(--text-dim);
}
</style>
