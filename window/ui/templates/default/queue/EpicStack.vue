<script setup lang="ts">
import { computed } from 'vue'
import type { Step, View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { icon, wholeSteps } from '../walk'
import DoneNumbers from './DoneNumbers.vue'
import Waiting from './Waiting.vue'

/** Куда уходит сделанное: общая ветка с номерами влитых задач, под ней ветки выпуска. */
const { view, words } = defineProps<{ view: View; words: Words }>()

const steps = computed(() => wholeSteps(view).map((s) => s.name))
const stages = computed(() => (['review', 'run'] as const).filter((name) => steps.value.includes(name)))
const stops = (name: Step['name']) => view.road.stops.includes(name)
</script>

<template>
  <section class="stack" :aria-label="words.wholeNext(view.road.epic)">
    <h2><Icon name="epic" />{{ words.wholeNext(view.road.epic) }}</h2>

    <div class="block first">
      <h3>
        <Icon :name="view.road.branch ? 'epic' : 'branch'" />{{ view.road.branch ? (view.road.epic ? words.branches.epic : words.branches.shared) : view.road.base }}
      </h3>
      <p v-if="view.road.branch" class="sub">{{ view.road.branch }}</p>
      <DoneNumbers :view="view" :words="words" />
      <p v-for="name in stages" :key="name" class="stage"><Icon :name="icon(name)" />{{ words.stepNames[name] }}</p>
    </div>

    <div v-if="steps.includes('base')" class="block" :class="{ stop: stops('base') }">
      <h3><Icon name="branch" />{{ view.road.base }}</h3>
      <p v-if="view.road.live" class="sub">{{ words.waitsRelease }}</p>
      <Waiting v-if="view.unreleased.length" :unreleased="view.unreleased" :words="words" />
    </div>
    <template v-if="view.road.live">
      <div class="block">
        <h3><Icon name="release" />{{ words.branches.release }}</h3>
      </div>
      <div class="block live" :class="{ stop: stops('live') }">
        <h3><Icon name="store" />{{ view.road.live }}</h3>
        <p class="sub">{{ words.withCustomers }}</p>
      </div>
    </template>
  </section>
</template>

<style scoped>
.stack {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

h2,
h3 {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0;
  font-size: 13px;
  font-weight: 600;
}

h2 {
  height: 18px;
  padding-left: 4px;
  margin-bottom: -4px;
  white-space: nowrap;
}

svg {
  width: 14px;
  height: 14px;
}

.block {
  position: relative;
  padding: 9px 11px;
  border-radius: 5px;
  background: var(--panel);
}

.first {
  flex: 1;
  border-radius: 12px;
}

.sub {
  padding-left: 21px;
  font-size: var(--small);
  line-height: 15px;
  color: var(--text-dim);
}

.stage {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 31px;
  color: var(--text-dim);
}

/* Черта над блоком: перед этим шагом очередь ждёт человека. */
.stop::before {
  content: '';
  position: absolute;
  top: -6px;
  left: 12px;
  width: 26px;
  height: 4px;
  border-radius: 2px;
  background: var(--you);
}

.live {
  background: var(--program);
  color: var(--program-on);
}

.live .sub {
  color: inherit;
}
</style>
