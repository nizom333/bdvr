<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { moment, type Core, type Demand, type Start, type Target, type View } from '../../../core'
import { refused, type Words } from '../../../words'
import { useNow } from '../now'
import Timeline from '../queue/Timeline.vue'
import { useTell } from '../inspector/tell'
import Calls from './Calls.vue'
import { levelOf, type Level } from './level'
import OwnTime from './OwnTime.vue'
import Rows from './Rows.vue'
import { said } from './shown'
import Unclear from './Unclear.vue'
import When from './When.vue'

/** Экран «Начать»: что будет, если запустить эпик или группу. `view` — живой снимок: на его перемену спрашиваем заново. */
const { core, words, path, target, view, selected, tell } = defineProps<{ core: Core; words: Words; path: string; target: Target; view: View; selected: string; tell: (what: Demand) => Promise<void> }>()
const emit = defineEmits<{ select: [id: string]; named: [title: string, state: string] }>()

const now = useNow()
const start = shallowRef<Start>()
const failed = ref('')
const at = ref<string | null>(null)
const parallel = ref(2)
const level = ref<Level>('important')
/** Что из выбранного уходит поручением. */
const calls = computed(() => ({ accept: level.value === 'trouble', always: level.value === 'always' }))
const { busy, trouble, tell: run } = useTell(words)

let asked = 0
let opened = ''
async function load() {
  const mine = ++asked
  try {
    const fresh = await core.start(path, target, at.value)
    if (mine !== asked) return
    start.value = fresh
    failed.value = ''
    const name = `${path} ${JSON.stringify(target)}`
    if (opened === name) return
    opened = name
    at.value = fresh.plan?.at ?? null
    parallel.value = fresh.plan?.parallel ?? fresh.parallel
    level.value = levelOf(fresh.plan ?? fresh)
    emit('named', fresh.view.progress?.title ?? '', words.start.fresh(words.table.count(fresh.view.queue.length), 'epic' in target))
    const first = fresh.unclear[0] ?? fresh.view.queue[0]?.id
    if (first) emit('select', first)
  } catch (e) {
    if (mine === asked) failed.value = refused(words, e)
  }
}
watch([() => view, () => target, at], load, { immediate: true })

const forecast = computed(() => start.value?.variants.find((v) => v.parallel === parallel.value && levelOf(v) === level.value)?.forecast ?? null)
const shown = computed<View | undefined>(() => start.value && { ...start.value.view, forecast: forecast.value, queue: said(start.value, forecast.value, words, now.value) })
/** Шкала не начатого идёт от его первого часа, а не от «сейчас». */
const opens = computed(() => {
  const from = forecast.value?.places.flat().map((s) => moment(s.from, now.value)) ?? []
  return from.length ? Math.min(...from) : now.value
})
const unclear = computed(() => shown.value?.queue.filter((r) => r.warn) ?? [])
const planned = computed(() => {
  const plan = start.value?.plan
  const time = (value: string | null) => (value ? Date.parse(value) : null)
  return !!plan && time(plan.at) === time(at.value) && plan.parallel === parallel.value && levelOf(plan) === level.value
})
const send = (what: Demand) => run(async () => (await tell(what), await load()))
</script>

<template>
  <div class="start">
    <p v-if="failed || trouble" class="trouble" role="alert">{{ failed || trouble }}</p>
    <template v-if="start && shown">
      <When v-model:at="at" v-model:parallel="parallel" :words="words" :now="now" :after="start.after" :planned="planned" :busy="busy" @put="send({ do: 'start', target, at, parallel, ...calls })" @cancel="send({ do: 'unstart', target })" />
      <p v-if="!start.led" class="idle">{{ start.command ? words.start.idle(start.command) : words.start.idleBare }}</p>
      <Calls v-model:level="level" :words="words" :start="start" :now="now" :parallel="parallel">
        <OwnTime v-model:at="at" :words="words" :now="now" />
      </Calls>
      <Unclear v-if="unclear.length" :core="core" :words="words" :path="path" :rows="unclear" @show="$emit('select', $event)" />
      <Rows :view="shown" :words="words" :selected="selected" @select="$emit('select', $event)" />
      <Timeline v-if="forecast" class="ahead" :view="shown" :words="words" :now="opens" :at="null" still @select="$emit('select', $event)" />
    </template>
  </div>
</template>

<style scoped>
.start {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  padding: 15px 19px 8px 14px;
  overflow: hidden auto;
  container-type: inline-size;
}

.start > * {
  flex: none;
}

.ahead {
  padding: 8px 0 0;
}

.idle,
.trouble {
  color: var(--you-text);
}

.idle {
  user-select: text;
}
</style>
