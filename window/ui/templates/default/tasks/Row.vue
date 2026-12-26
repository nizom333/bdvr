<script setup lang="ts">
import { computed, inject } from 'vue'
import type { Row } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { ICONS } from '../inspector/modes'
import { OpenTask } from '../session/inject'
import { sign } from '../sign'
import Path from './Path.vue'

const { row, words, selected } = defineProps<{ row: Row; words: Words; selected: boolean }>()

const windowed = inject(OpenTask, () => {}, true)
const look = computed(() => sign(row))
const mode = computed(() => row.mode)
const signs = computed(() => [
  ...(row.bug ? [{ icon: 'bug' as const, name: words.create.kinds.bug }] : []),
  ...(row.risky ? [{ icon: 'money' as const, name: words.risk }] : []),
  ...(row.complexity ? [{ icon: row.complexity, name: `${words.level}: ${words.levels[row.complexity]}` }] : []),
])
</script>

<template>
  <li role="option" :aria-selected="selected" class="cells" :class="look.tone" @dblclick="windowed(row.id, $event.currentTarget as Element)">
    <Icon class="sign" :name="look.icon" />
    <span class="one number">{{ row.number }}</span>
    <span class="one title">{{ row.title }}</span>
    <span class="one said">{{ row.words }}</span>
    <Path class="path" :row="row" />
    <span class="one mode"><Icon :name="ICONS[mode]" />{{ words.modes[mode] }}</span>
    <span class="signs">
      <span v-for="s in signs" :key="s.icon" role="img" :aria-label="s.name"><Icon :name="s.icon" /></span>
    </span>
  </li>
</template>

<style scoped>
/* Высоту знает и Table. */
li {
  height: 28px;
  border-radius: 6px;
}

li:hover {
  background: var(--wash);
}

li[aria-selected='true'] {
  background: var(--program);
  color: var(--program-on);
}

.one {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.title {
  font-weight: 500;
}

.number,
.said,
.signs,
.idle .sign {
  color: var(--text-dim);
}

.you .sign,
.you .said {
  color: var(--you-text);
}

.you .said {
  font-weight: 500;
}

.agent .sign {
  color: var(--agent);
}

li[aria-selected='true'] :is(.sign, .said) {
  color: var(--program-on);
}

li[aria-selected='true'] :is(.number, .signs, .sign) {
  color: var(--program-on);
  opacity: 0.85;
}

li[aria-selected='true'] .path :deep(.ahead) {
  stroke: var(--program-on);
}

li[aria-selected='true'] .path :deep(.program) {
  fill: var(--program-on);
}

.mode {
  display: flex;
  align-items: center;
  gap: 6px;
}

svg {
  flex: none;
  width: 14px;
  height: 14px;
}

.path {
  width: 84px;
  height: 11px;
}

.mode svg {
  width: 13px;
  height: 13px;
}

.signs {
  display: flex;
  gap: 5px;
}

.signs > span {
  display: flex;
}
</style>
