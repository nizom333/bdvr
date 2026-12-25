<script setup lang="ts">
import { computed } from 'vue'
import { moment, type Step, type View } from '../../../core'
import type { Words } from '../../../words'
import { useNow } from '../now'
import { stepName } from '../walk'
import { clock } from './clock'
import EpicStep from './EpicStep.vue'

/** Что будет после задач — со всем эпиком сразу. Нет таких шагов — нет и колонки. */
const { view, words } = defineProps<{ view: View; words: Words }>()
const now = useNow()

const steps = computed(() => view.queue[0]?.steps.slice(4) ?? [])

function when(step: Step) {
  if (step.state === 'now') return words.stepState.now
  if (step.state === 'you') return words.stepState.you
  if (step.state === 'done') return step.to ? words.list.at(clock(step.to, words)) : words.stepState.done
  const yours = view.road.stops.includes(step.name)
  if (step.name === 'live') return yours ? words.list.youRelease : ''
  const stage = step.name === 'base' ? 'merge' : step.name === 'review' || step.name === 'run' ? step.name : null
  if (!stage || !view.forecast) return ''
  const ahead = view.forecast.places.flat().find((a) => 'stage' in a.what && a.what.stage === stage)
  const at = stage === 'merge' ? view.forecast.end : ahead?.to
  const said = at ? words.list.about(clock(moment(at, now.value), words)) : ''
  return [said, stage === 'merge' && yours ? words.list.youRead : ''].filter(Boolean).join(', ')
}

function name(step: Step) {
  if (step.name === 'base') return view.road.base
  if (step.name === 'live') return view.road.live ?? ''
  if (step.name === 'run') return words.list.fullRun
  return stepName(words, view, step.name)
}
</script>

<template>
  <section v-if="steps.length" class="whole">
    <h2>{{ view.road.epic ? words.list.whole : words.list.all }}</h2>
    <ol>
      <EpicStep
        v-for="step in steps"
        :key="step.name"
        :step="step"
        :name="name(step)"
        :when="when(step)"
        :stop="view.road.stops.includes(step.name) ? words.stopBefore : ''"
      />
    </ol>
  </section>
</template>

<style scoped>
.whole {
  display: flex;
  flex-direction: column;
  flex: none;
  width: 166px;
}

h2 {
  margin: 7px 0 4px 12px;
  overflow: hidden;
  color: var(--text-dim);
  font-size: var(--small);
  font-weight: 500;
  line-height: 18px;
  white-space: nowrap;
}

ol {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow: hidden auto;
  list-style: none;
}

@container (max-width: 700px) {
  .whole {
    width: 40px;
  }

  h2 {
    visibility: hidden;
  }
}
</style>
