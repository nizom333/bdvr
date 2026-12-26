<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef } from 'vue'
import type { View } from '../../../core'
import { turn } from '../../../motion'
import { camera, CUBE, type FloorKey, place, route, stopsAt, stored, type Stored, YAW } from '../../../scheme'
import type { Words } from '../../../words'
import { walk } from '../walk'
import Controls from './Controls.vue'
import Cube from './Cube.vue'
import Floor from './Floor.vue'
import { useSigns } from './signs'
import Signs from './Signs.vue'

const { view, words, selected, floor } = defineProps<{ view: View; words: Words; selected: string; floor?: FloorKey }>()
const emit = defineEmits<{ select: [id: string]; floor: [key: FloorKey] }>()

const stage = useTemplateRef('stage')
const signsRef = useTemplateRef('signsRef')
/** Размер схемы в окне образца, пока страница не сказала свой. */
const size = ref({ width: 812, height: 482 })
const offset = ref(0)

const names = computed(() => view.queue[0]?.steps.map((s) => s.name) ?? [])
const scene = computed(() => place(names.value, view.queue, !!view.road.branch))
/** Коробка всей очереди занимает этаж одна. */
const stock = computed((): Stored[] => {
  const kept = stored(scene.value.floors, view.unreleased, view.version).filter((s) => s.id !== 'version' || scene.value.box?.floor !== 'live')
  const rest = scene.value.rest
  const side = CUBE * 0.84
  return rest ? [...kept, { ...rest, id: 'waits:rest', size: [side, side, side], tone: 'far', number: `+${rest.count}` }] : kept
})
const eye = computed(() => camera(scene.value.floors, size.value.width, size.value.height, YAW + offset.value))
const at = computed(() => walk(view, selected))
const here = computed(() => (at.value?.tone === 'done' || at.value?.tone === 'idle' ? undefined : at.value?.steps[at.value.at]?.name))

const empty = computed(() => {
  if (view.queue.length) return ''
  if (view.reading) return words.reading
  return view.progress ? words.emptyQueue : words.noQueue
})

/** Четыре дорожки всегда; в ветке задачи — по одной на задачу. */
const RAILS = [-66, -22, 22, 66]
const gates = computed(() => {
  const row = view.queue.find((r) => r.id === selected)
  // Перед шагом, у которого задача ждёт человека, стоит её кубик: черта закрыла бы его.
  const passed = new Set(row?.steps.filter((s) => s.state === 'done' || s.state === 'you').map((s) => s.name))
  // В ветке задачи забор стоит на дорожке выбранной задачи.
  const lane = scene.value.cubes.find((c) => c.id === selected)?.y ?? 0
  return stopsAt(scene.value.floors, [...new Set([...(row?.stops ?? []), ...view.road.stops])].filter((s) => !passed.has(s))).map((g) => (g.floor === 'task' ? { ...g, y: lane } : g))
})
const way = computed(() => {
  const from = scene.value.cubes.find((c) => c.id === selected)
  return from ? route(eye.value, scene.value.floors, from) : ''
})
const { signs, labels, solid } = useSigns(
  () => ({ view, words, selected, floor, names: names.value, stock: stock.value, scene: scene.value, at: at.value, here: here.value }),
)

/** Поворот на десять градусов; дальше правая грань кубика пропадает или камера смотрит вдоль этажей. */
async function rotate(by: number) {
  const after = turn(stage.value!)
  offset.value = Math.min(34, Math.max(-17, offset.value + by))
  await nextTick()
  signsRef.value?.arrange()
  after()
}

let observer: ResizeObserver | undefined
function measure() {
  const { clientWidth: width, clientHeight: height } = stage.value!
  if (width && height) size.value = { width, height }
}
onMounted(() => {
  measure()
  // В jsdom ResizeObserver нет.
  if (window.ResizeObserver) (observer = new ResizeObserver(measure)).observe(stage.value!)
})
onBeforeUnmount(() => observer?.disconnect())
</script>

<template>
  <div ref="stage" class="stage" role="group" :aria-label="words.scheme.label">
    <p v-if="empty" class="empty">{{ empty }}</p>
    <template v-else>
      <Floor
        v-for="f in scene.floors"
        :key="f.key"
        :camera="eye"
        :floor="f"
        :here="f.steps.includes(here!) ? here : undefined"
        :current="f.steps.includes(here!)"
        :selected="floor === f.key"
        :rows="f.key === 'task' ? RAILS : [0]"
        :name="`${words.scheme.floor}: ${signs.find((s) => s.id === `floor:${f.key}`)?.text}`"
        @pick="emit('floor', f.key)"
      />
      <svg class="route" aria-hidden="true"><path v-if="way" :d="way" /></svg>
      <Cube v-for="g in gates" :key="g.pad" :camera="eye" :spot="g" :size="[8, 42, 30]" tone="you" still />
      <Cube
        v-for="c in scene.cubes"
        :key="c.id"
        :camera="eye"
        :spot="c"
        :size="[CUBE * c.scale, CUBE * c.scale, CUBE * c.scale]"
        :tone="c.tone"
        :number="c.number"
        :selected="c.id === selected"
        :name="`${words.cardTask(c.number)}: ${c.title}`"
        @pick="emit('select', c.id)"
      />
      <Cube v-for="s in stock" :key="s.id" :camera="eye" :spot="s" :size="s.size" :tone="s.tone" :number="s.number" :icon="s.icon" still />
      <Cube v-if="scene.box" :camera="eye" :spot="scene.box" :size="scene.box.floor === 'release' ? [74, 74, 46] : [54, 54, 40]" tone="program" icon="epic" still />
      <Signs ref="signsRef" :camera="eye" :size="size" :signs="signs" :labels="labels" :cubes="solid" @floor="(key) => emit('floor', key)" @select="(id) => emit('select', id)" />
      <Controls :words="words" @turn="rotate" />
    </template>
  </div>
</template>

<style scoped>
.stage {
  position: relative;
  isolation: isolate;
  flex: 1 1 380px;
  min-height: 330px;
  margin: 4px 14px 2px;
  border-radius: 14px;
  background: radial-gradient(120% 90% at 30% 0%, color-mix(in oklab, var(--stage) 40%, var(--page)), var(--stage) 70%);
  overflow: hidden;
}

.route {
  position: absolute;
  inset: 0;
  z-index: 1;
  width: 100%;
  height: 100%;
  pointer-events: none;
}

path {
  fill: none;
  stroke: var(--text);
  stroke-width: 2.6;
  stroke-linecap: round;
  stroke-dasharray: 0.1 8;
  opacity: 0.62;
}

.empty {
  padding: 16px;
  color: var(--text-dim);
}
</style>
