<script setup lang="ts">
import { computed, nextTick, useTemplateRef, watch } from 'vue'
import { descend, move, vRing } from '../../../motion'
import { type Camera, depth, faces, project, type Spot, type Stored, type Tone } from '../../../scheme'
import Icon from '../Icon.vue'

const props = defineProps<{ camera: Camera; spot: Spot & { up?: number }; size: [number, number, number]; tone: Tone | Stored['tone']; number?: string; icon?: Stored['icon']; selected?: boolean; name?: string; still?: boolean }>()
const emit = defineEmits<{ pick: [] }>()

const sides = computed(() => faces(props.camera, ...props.size))
const at = computed(() => {
  const { x, y, z } = props.spot
  const [sx, sy] = project(props.camera, x, y, z)
  return { transform: `translate(${sx}px, ${sy}px)`, zIndex: depth(props.camera, x, y, z) }
})

/** Тень остаётся на этаже, брусок приподнят. */
const lifted = computed(() => ({ transform: `translateY(${-(props.spot.up ?? 0) * props.camera.k * props.camera.sa}px)` }))

const hop = useTemplateRef('hop')
// Только переезд по миру: поворот и размер окна меняют место на экране, но не задачу.
watch(
  () => [props.spot.floor, `${props.spot.x} ${props.spot.y}`] as const,
  async ([floor, xy], [was, old]) => {
    if (floor === was && xy === old) return
    const from = hop.value!.getBoundingClientRect()
    await nextTick()
    if (hop.value) (floor === was ? move : descend)(hop.value, from)
  },
)
const px = (width: number, height: number) => ({ width: `${width}px`, height: `${height}px` })
const box = computed(() => {
  const [w, d, h] = props.size
  return { top: px(w, d), front: px(w, h), side: px(d, h) }
})
/** Номер целиком на грани: длинный — мельче. 0,62 — ширина жирной цифры в кегле. */
const type = computed(() => ({ fontSize: `${Math.min(17, (props.size[0] - 4) / ((props.number?.length || 1) * 0.62))}px` }))
</script>

<template>
  <component
    :is="still ? 'span' : 'button'"
    :type="still ? undefined : 'button'"
    class="cube"
    :class="[tone, { selected }]"
    :style="at"
    :aria-label="name"
    :aria-pressed="still ? undefined : !!selected"
    :aria-hidden="still"
    data-turn
    @click="emit('pick')"
  >
    <span ref="hop" class="hop">
      <span class="shade" :style="[box.top, { transform: sides.floor }]" data-turn>
        <i v-if="tone === 'agent' || tone === 'program'" v-ring></i>
      </span>
      <span class="body" :style="lifted" data-turn>
        <span class="side" :style="[box.side, { transform: sides.side }]" data-turn></span>
        <span class="front" :style="[box.front, type, { transform: sides.front }]" data-turn><Icon v-if="icon" :name="icon" />{{ number }}</span>
        <span class="top" :style="[box.top, { transform: sides.top }]" data-turn></span>
      </span>
    </span>
  </component>
</template>

<style scoped>
.cube {
  --c: color-mix(in oklab, var(--text) 17%, var(--page));
  --ct: var(--text);

  position: absolute;
  top: 0;
  left: 0;
  width: 0;
  height: 0;
  padding: 0;
  border: 0;
  background: none;
}

.hop,
.hop span,
i {
  position: absolute;
  top: 0;
  left: 0;
}

.hop span {
  transform-origin: 0 0;
}

.shade,
i {
  border-radius: 8px;
}

.shade {
  background: var(--deep);
}

i {
  inset: 0;
  box-shadow: 0 0 0 2.5px var(--c);
}

.selected .shade {
  background: transparent;
  box-shadow: 0 0 0 3.5px var(--text);
}

.top {
  background: color-mix(in oklab, var(--c), #fff 15%);
}

.front {
  display: grid;
  place-items: center;
  background: var(--c);
  color: var(--ct);
  font-weight: 700;
  white-space: nowrap;
}

.front svg {
  width: 20px;
  height: 20px;
}

.side {
  background: color-mix(in oklab, var(--c), #000 24%);
}

.cube:focus-visible {
  outline: 0;

  & .top {
  box-shadow: inset 0 0 0 3px var(--ct);
  }
}
</style>

<style scoped src="./tones.css"></style>
