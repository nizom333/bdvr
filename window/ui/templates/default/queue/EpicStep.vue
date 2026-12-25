<script setup lang="ts">
import type { Step } from '../../../core'
import Tile from '../parts/Tile.vue'
import { icon } from '../walk'

/** `stop` — что сказать о метке остановки; пусто — её нет. */
defineProps<{ step: Step; name: string; when: string; stop: string }>()
</script>

<template>
  <li :class="step.state">
    <span v-if="stop" class="stop" role="img" :aria-label="stop"></span>
    <Tile :tone="step.state === 'you' ? 'you' : step.state === 'now' ? 'program' : 'plain'" :name="step.state === 'done' ? 'done' : icon(step.name)" />
    <div>
      <p class="name">{{ name }}</p>
      <p class="when">{{ when }}</p>
    </div>
  </li>
</template>

<style scoped>
li {
  position: relative;
  display: flex;
  flex: none;
  align-items: center;
  gap: 9px;
  height: 71px;
  padding: 0 9px;
  border-radius: 4px;
  background: var(--panel);
}

/* Пунктир от значка к значку. */
li + li::before,
li:not(:last-child)::after {
  content: '';
  position: absolute;
  left: 20px;
  border-left: 2px dotted var(--text-dim);
  opacity: 0.6;
}

li + li::before {
  top: -3px;
  height: 27px;
}

li:not(:last-child)::after {
  top: 47px;
  bottom: 0;
}

.stop {
  position: absolute;
  top: 2px;
  left: 8px;
  z-index: 1;
  width: 26px;
  height: 4px;
  border-radius: 2px;
  background: var(--you);
}

div {
  min-width: 0;
}

.name {
  overflow: hidden;
  font-weight: 600;
  line-height: 16px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.when {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.you .when {
  color: var(--you-text);
}

@container (max-width: 700px) {
  li {
    justify-content: center;
    padding: 0;
  }

  li::before,
  li::after,
  .stop {
    left: 7px;
  }

  li::before,
  li::after {
    left: 19px;
  }

  /* Название остаётся для VoiceOver. */
  div {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
}
</style>
