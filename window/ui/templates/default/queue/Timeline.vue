<script setup lang="ts">
import { computed, ref } from 'vue'
import type { View } from '../../../core'
import { heading, timeline } from '../../../timeline'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import { clock } from './clock'
import TimelineNow from './TimelineNow.vue'
import TimelineTrack, { share, type Hover } from './TimelineTrack.vue'

/** Шкала под очередью: слева прошлое, черта «сейчас», справа прогноз. `at` — докуда пущено время. */
/** `still` — прогноз ещё не начатого: пускать по нему время некуда. */
const { view, words, now, at, still } = defineProps<{ view: View; words: Words; now: number; at: number | null; still?: boolean }>()
defineEmits<{ select: [id: string]; play: []; stop: [] }>()

const t = computed(() => words.timeline)
const seen = computed(() => at ?? now)
const model = computed(() => timeline(view, now, seen.value))
const rows = computed(() => new Map(view.queue.map((r) => [r.id, r])))
const line = computed(() => share(seen.value, model.value))
const hover = ref<Hover | null>(null)
const ahead = computed(() => !!view.forecast && [...model.value.lanes.flat(), ...model.value.you].some((bar) => bar.to > now))

const ticks = computed(() => {
  const { start, finish } = model.value
  const span = (finish - start) / 60_000
  const every = (span > 360 ? 60 : 30) * 60_000
  const all = Array.from({ length: Math.floor((finish - start) / every) + 1 }, (_, i) => start + i * every)
  // Подписи у самого края не хватило бы места.
  return all.map((tick) => ({ left: share(tick, model.value), time: clock(tick, words) })).filter((tick) => tick.left < 97)
})

const head = computed(() => {
  const said = heading(view, model.value, at, words)
  // Срок не начатого держится, только пока агент не спросит.
  return still && model.value.end !== null ? { ...said, note: said.note.replace(/\.?$/, words.start.unless) } : said
})
</script>

<template>
  <section class="timeline" :aria-label="t.label">
    <header>
      <h2>{{ head.title }}</h2>
      <p role="status">{{ head.note }}</p>
      <Button v-if="!still && (ahead || at !== null)" kind="clear" small @click="at === null ? $emit('play') : $emit('stop')">
        <Icon :name="at === null ? 'play' : 'pause'" />{{ at === null ? t.play : t.stop }}
      </Button>
    </header>
    <div class="lanes">
      <div v-for="(bars, i) in model.lanes" :key="i" class="lane">
        <span class="name"><Icon name="model" />{{ t.place(i + 1) }}</span>
        <TimelineTrack :bars="bars" :scale="model" :seen="seen" :rows="rows" :words="words" @pick="$emit('select', $event)" @hover="hover = $event" />
      </div>
      <div class="lane">
        <span class="name you"><Icon name="self" />{{ t.you }}</span>
        <TimelineTrack stacked :bars="model.you" :scale="model" :seen="seen" :rows="rows" :words="words" @pick="$emit('select', $event)" @hover="hover = $event" />
      </div>
      <TimelineNow :left="line" :label="still ? '' : at === null ? t.now : t.seen(clock(at, words))" :hint="at === null && view.forecast ? t.ahead : ''" :foreseen="at !== null" />
      <p v-if="hover" class="tip" role="tooltip" :style="{ left: `${hover.at}%`, top: `${hover.top}px`, transform: `translate(-${hover.at}%, -100%)` }">{{ hover.text }}</p>
    </div>
    <div class="axis" aria-hidden="true">
      <span v-for="tick in ticks" :key="tick.time" :style="{ left: `${tick.left}%` }">{{ tick.time }}</span>
    </div>
  </section>
</template>

<style scoped>
.timeline {
  flex: none;
  padding: 20px 14px 0;
}

header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  min-height: 24px;
  margin-bottom: 22px;
}

h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}

header p {
  flex: 1;
  color: var(--text-dim);
}

header svg {
  width: 12px;
  height: 12px;
}

.lanes {
  position: relative;
}

.lane {
  display: flex;
  align-items: center;
  margin-bottom: 3px;
}

.name {
  display: flex;
  flex: none;
  align-items: center;
  gap: 6px;
  width: 78px;
  color: var(--text-dim);
  font-size: var(--small);
}

.name.you {
  color: var(--text);
  font-weight: 600;
}

.name svg { width: 13px; height: 13px; }

.tip {
  position: absolute;
  z-index: 2;
  width: max-content;
  max-width: 280px;
  margin-top: -6px;
  padding: 4px 8px;
  border-radius: 7px;
  background: var(--menu);
  box-shadow: var(--shadow);
  font-size: var(--small);
  pointer-events: none;
}

.axis {
  position: relative;
  height: 24px;
  margin-left: 78px;
}

.axis span {
  position: absolute;
  top: 3px;
  padding-left: 4px;
  border-left: 1px solid var(--line);
  color: var(--text-dim);
  font-size: 11px;
}
</style>
