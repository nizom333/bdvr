<script lang="ts">
export interface Tile {
  tone: 'you' | 'agent' | 'program' | 'paused'
  word: string
  under: string
  icon: IconName | null
}
</script>

<script setup lang="ts">
import { vRun } from '../../../motion'
import Icon, { type IconName } from '../Icon.vue'

/** Плитка нынешнего шага: слово, время и значок; у работающего ходит полоска. */
defineProps<{ tile: Tile }>()
</script>

<template>
  <div class="tile" :class="tile.tone">
    <span>{{ tile.word }}</span>
    <span class="under">{{ tile.under }}</span>
    <Icon v-if="tile.icon" :name="tile.icon" />
    <i v-if="tile.tone === 'agent' || tile.tone === 'program'" v-run class="run" aria-hidden="true"></i>
  </div>
</template>

<style scoped>
.tile {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100%;
  padding: 8px 4px 0 9px;
  overflow: hidden;
  border-radius: 4px;
  font-size: 12px;
  font-weight: 500;
  line-height: 15px;
  white-space: nowrap;
}

.under {
  font-weight: 400;
}

.tile svg {
  position: absolute;
  top: 7px;
  right: 6px;
  width: 13px;
  height: 13px;
  opacity: 0.9;
}

.you {
  background: var(--you);
  color: var(--you-on);
}

.agent {
  background: var(--agent);
  color: var(--agent-on);
}

.program {
  background: var(--program);
  color: var(--program-on);
}

.paused {
  border: 1px solid var(--agent);
  background: color-mix(in srgb, var(--agent) 13%, var(--page));
  color: var(--agent);
}

.run {
  position: absolute;
  bottom: 5px;
  left: 9px;
  width: 12px;
  height: 2px;
  border-radius: 1px;
  background: currentColor;
  opacity: 0.7;
}

/* В узкой колонке значок налезает на слово: остаётся слово. */
@container (max-width: 760px) {
  .tile svg {
    display: none;
  }

  .tile {
    padding-left: 5px;
  }
}
</style>
