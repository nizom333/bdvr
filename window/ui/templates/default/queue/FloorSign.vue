<script setup lang="ts">
import Icon from '../Icon.vue'
import type { Sign } from './marks'

defineProps<{ sign: Sign; at: string }>()
defineEmits<{ pick: [] }>()
</script>

<template>
  <div class="sign" :class="sign.kind" :style="{ transform: at }" :data-sign="sign.id" data-turn>
    <button type="button" :class="[sign.tone, { selected: sign.selected }]" @click="$emit('pick')">
      <template v-if="sign.kind === 'name'">
        <strong :class="{ code: sign.code }"><Icon v-if="sign.icon" :name="sign.icon" />{{ sign.text }}</strong>
        <span>{{ sign.note }}</span>
      </template>
      <template v-else>{{ sign.text }}</template>
    </button>
  </div>
</template>

<style scoped>
.sign {
  position: absolute;
  top: 0;
  left: 0;
}

button {
  position: absolute;
  padding: 0;
  border: 0;
  background: none;
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
  white-space: nowrap;
  pointer-events: auto;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

button :deep(svg) {
  width: 12px;
  height: 12px;
}

.name button {
  top: -9px;
  right: 18px;
  padding: 2px 6px;
  border-radius: 6px;
  text-align: right;
}

.name strong {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  color: var(--text);
  font-size: 13px;
}

.name strong.code {
  font-family: ui-monospace, Menlo, Consolas, monospace;
}

.name span {
  display: block;
}

.tight .name span,
.snug .step button:not(.here) {
  display: none;
}

.name button.selected,
.name button:hover {
  background: var(--panel-strong);
}

.step button {
  top: 11px;
  left: 0;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 19px;
  padding: 0 6px;
  border-radius: 6px;
  transform: translateX(-50%);
}

.step button.here {
  background: var(--program);
  color: var(--program-on);
}

.step button.here.agent {
  background: var(--agent);
  color: var(--agent-on);
}

.step button.here.you {
  background: var(--you);
  color: var(--you-on);
}
</style>
