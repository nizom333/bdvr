<script setup lang="ts">
import { computed } from 'vue'
import { type Camera, type Floor, type Name, plane } from '../../../scheme'
import Icon from '../Icon.vue'
import { icon } from '../walk'

const props = defineProps<{ camera: Camera; floor: Floor; here?: Name | 'wait'; selected: boolean; current: boolean; rows: number[]; name: string }>()
const emit = defineEmits<{ pick: [] }>()

/** Торец этажа — несколько копий друг под другом. */
const EDGES = [-10, -8, -6, -4, -2]

const at = (dz: number) => {
  const { x, z, w, d } = props.floor
  return { width: `${w}px`, height: `${d}px`, transform: plane(props.camera, x, -d / 2, z + dz) }
}
// Этаж из одного шага на клетки не делится.
const pads = computed(() => (props.floor.pads.length > 1 ? props.floor.pads : []).map((p) => ({ ...p, style: { left: `${p.x - p.w / 2 - props.floor.x + 3}px`, width: `${p.w - 6}px` } })))
</script>

<template>
  <div class="floor" :class="[floor.key, { selected, current }]">
    <span class="shade" :style="at(-40)" data-turn></span>
    <span v-for="dz in EDGES" :key="dz" class="edge" :style="at(dz)" data-turn></span>
    <button type="button" class="top" :style="at(0)" :aria-label="name" :aria-pressed="selected" data-turn @click="emit('pick')">
      <i v-for="y in rows" :key="y" class="rail" :style="{ top: `${floor.d / 2 + y}px` }"></i>
      <span v-for="p in pads" :key="p.step" class="pad" :class="{ here: p.step === here }" :style="p.style">
        <Icon :name="p.step === 'wait' ? 'wait' : icon(p.step)" />
      </span>
    </button>
  </div>
</template>

<style scoped>
.floor {
  --face: var(--floor);
  --side: var(--edge);
}

.live {
  --face: color-mix(in oklab, var(--program) 89%, var(--floor));
  --side: var(--live-edge);
}

.floor > * {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: 13px;
  transform-origin: 0 0;
}

.shade {
  background: var(--deep);
  box-shadow: 0 0 34px 14px var(--deep);
  opacity: 0.5;
}

.edge {
  background: var(--side);
}

.top {
  padding: 0;
  border: 0;
  background: var(--face);
  color: color-mix(in oklab, var(--text) 34%, var(--page));
  box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--text) 5%, transparent);
}

.current .top {
  box-shadow: inset 0 0 0 1.5px color-mix(in oklab, var(--text) 34%, transparent);
}

.selected .top {
  box-shadow: inset 0 0 0 2.5px var(--text);
}

.live .top {
  color: color-mix(in oklab, var(--program-on) 38%, var(--program));
}

.live .pad {
  background: color-mix(in oklab, var(--program-on) 8%, transparent);
}

.top:hover {
  background-image: linear-gradient(color-mix(in oklab, var(--text) 4%, transparent) 0 0);
}

.top:focus-visible {
  outline: 2px solid var(--text-dim);
}

.rail {
  position: absolute;
  right: 6px;
  left: 6px;
  height: 2px;
  margin-top: -1px;
  background: repeating-linear-gradient(90deg, var(--text-dim) 0 2px, transparent 2px 6px);
  opacity: 0.4;
}

.pad {
  position: absolute;
  top: 8px;
  bottom: 8px;
  display: grid;
  place-items: end center;
  padding-bottom: 7px;
  border-radius: 7px;
  background: color-mix(in oklab, var(--text) 4%, transparent);
}

.pad.here {
  background: color-mix(in oklab, var(--text) 11%, transparent);
}

.pad :deep(svg) {
  width: 24px;
  height: 24px;
}
</style>
