<script setup lang="ts">
import Icon, { type IconName } from '../Icon.vue'

/** Значок на плитке: цвет говорит, кто сейчас занят. `ink` — на оранжевой карточке. */
defineProps<{ name: IconName; tone?: 'plain' | 'you' | 'agent' | 'program' | 'ink' | 'idle' | 'mine'; size?: 'small' | 'medium' | 'large'; number?: string }>()
</script>

<template>
  <span :class="[tone ?? 'plain', size ?? 'medium']"><Icon :name="name" /><b v-if="number">{{ number }}</b></span>
</template>

<style scoped>
span {
  display: grid;
  place-items: center;
  flex: none;
}

b {
  display: none;
  font-size: 12px;
}

/* В сжатой панели задачу узнают по номеру, а не по значку. */
.compact b {
  display: block;
}

.compact b:not(:empty) + i,
.compact svg:has(+ b) {
  display: none;
}

.small {
  width: 22px;
  height: 22px;
  border-radius: 6.5px;
}

.small svg {
  width: 12px;
  height: 12px;
}

.medium {
  width: 26px;
  height: 26px;
  border-radius: 7px;
}

.medium svg {
  width: 14px;
  height: 14px;
}

.large {
  width: 28px;
  height: 28px;
  border-radius: 8px;
}

.plain {
  background: var(--raised);
  box-shadow: var(--shadow-small);
  color: var(--text-dim);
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

.mine {
  background: var(--you-soft);
  box-shadow: inset 0 0 0 1px var(--you);
}

.ink {
  background: var(--you-on);
  color: #ffffff;
}
</style>
