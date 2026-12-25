<script setup lang="ts">
import type { Directive } from 'vue'
import type { Step } from '../../core'
import { stop } from '../../motion'
import Icon from './Icon.vue'
import { icon } from './walk'

/** Один шаг пути: значок с подписью и черта остановки перед ним. */
defineProps<{ step: Step; name: string; short: string; spoken: string; tone: string; current: boolean; stopped: boolean; first: boolean; last: boolean }>()

const vStop: Directive<HTMLElement> = { mounted: stop }
</script>

<template>
  <div class="cell" :class="{ first, last }" role="listitem" :aria-label="spoken" :aria-current="current ? 'step' : undefined">
    <i v-if="stopped" v-stop class="stop" aria-hidden="true"></i>
    <span class="rail"><span class="tile" :class="tone"><Icon :name="icon(step.name)" /></span></span>
    <span class="name full">{{ name }}</span>
    <span class="name short">{{ short }}</span>
  </div>
</template>

<style scoped>
.cell {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  min-width: 0;
  color: var(--text-dim);
}

.rail {
  display: grid;
  place-items: center;
  align-self: stretch;
  height: 29px;
}

/* Точки пути идут сквозь блоки: заходят и в промежуток между ними. */
.rail::before {
  content: '';
  position: absolute;
  top: 13.5px;
  left: -2px;
  right: -2px;
  border-top: 2px dotted var(--text-dim);
  opacity: 0.45;
}

.first .rail::before {
  left: 50%;
}

.last .rail::before {
  right: 50%;
}

.tile {
  position: relative;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border-radius: 7px;
  background: var(--raised);
  box-shadow: var(--shadow-small);
}

.tile svg {
  width: 14px;
  height: 14px;
}

[aria-current] .tile {
  width: 27px;
  height: 27px;
}

[aria-current] .tile svg {
  width: 16px;
  height: 16px;
}

[aria-current] {
  color: var(--text);
  font-weight: 600;
}

.done,
.program { background: var(--program); color: var(--program-on); }
.you { background: var(--you); color: var(--you-on); }
.agent { background: var(--agent); color: var(--agent-on); }

.idle {
  border: 2px solid var(--text);
  color: var(--text);
}

.stop {
  position: absolute;
  z-index: 1;
  top: 4px;
  left: -3.5px;
  width: 4px;
  height: 22px;
  border-radius: 2px;
  background: var(--you);
}

.name {
  max-width: 100%;
  font-size: var(--small);
  line-height: 15px;
  white-space: nowrap;
}

.short {
  display: none;
}

/* Ширину меряет `Path`. */
@container (max-width: 760px) {
  .full {
    display: none;
  }

  .short {
    display: block;
  }
}

/* Совсем узко: подписан только нынешний шаг. */
@container (max-width: 500px) {
  .cell:not([aria-current]) .name {
    visibility: hidden;
  }
}
</style>
