<script setup lang="ts">
import { computed } from 'vue'
import type { Row } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import Path from './Path.vue'
import { sign } from './sign'

const { row, words, tab } = defineProps<{ row: Row; words: Words; tab: 'queue' | 'tasks'; selected: boolean }>()

const look = computed(() => sign(row))
// Ниже третьей ступени отступ не растёт: названию нужно место.
const depth = computed(() => `depth-${Math.min(row.depth, 3)}`)
</script>

<template>
  <li role="option" :aria-selected="selected" :class="[`columns-${tab}`, look.tone]">
    <Icon class="sign" :name="look.icon" />
    <span class="one number" :title="row.id">{{ row.number }}</span>
    <span class="name" :class="depth">
      <span class="one title" :title="row.title">{{ row.title }}</span>
      <span v-if="tab === 'queue'" class="one said" :title="row.words">{{ row.words }}</span>
    </span>
    <Path v-if="tab === 'queue'" :step="row.step" :tone="look.tone" :words="words" />
    <template v-else>
      <span class="one said" :title="row.words">{{ row.words }}</span>
      <span class="level" :title="row.complexity ? `${words.level}: ${words.levels[row.complexity]}` : undefined">
        <Icon v-if="row.complexity" :name="row.complexity" />
      </span>
    </template>
  </li>
</template>

<style scoped>
li {
  height: 32px;
  border-radius: var(--radius);
}

/* Высоты строк знает и TaskList: по ним он считает, что рисовать. */
.columns-queue {
  height: 48px;
  border-bottom: 4px solid var(--page);
  background: var(--panel);
}

li:hover {
  background: var(--hover);
}

li[aria-selected='true'] {
  background: var(--panel-strong);
}

.one {
  display: block;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.name {
  min-width: 0;
}

.depth-1 {
  padding-left: 16px;
}

.depth-2 {
  padding-left: 32px;
}

.depth-3 {
  padding-left: 48px;
}

.number,
.said,
.level,
.idle .sign {
  color: var(--text-dim);
}

.said {
  font-size: var(--small);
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

.level {
  display: flex;
  justify-content: center;
}
</style>
