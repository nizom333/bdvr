<script lang="ts">
export interface Button {
  /** Имя для VoiceOver: на кнопке только значок. */
  label: string
  icon: IconName
  disabled?: boolean
  pressed?: boolean
  turned?: boolean
  run: () => void
}
</script>

<script setup lang="ts">
import { press } from '../../../motion'
import Icon, { type IconName } from '../Icon.vue'

defineProps<{ items: Button[] }>()
</script>

<template>
  <div class="group">
    <button v-for="(b, i) in items" :key="i" type="button" :aria-label="b.label" :aria-pressed="b.pressed" :disabled="b.disabled" @pointerdown="press" @click="b.run">
      <Icon :class="{ turned: b.turned }" :name="b.icon" />
    </button>
  </div>
</template>

<style scoped>
.group {
  display: flex;
  flex: none;
  padding: 1px;
  border-radius: 9px;
  background: var(--panel);
}

button {
  display: grid;
  place-items: center;
  width: 28px;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: var(--text);
}

button:hover:enabled {
  background: var(--wash);
}

button:disabled {
  opacity: 0.42;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}

svg {
  width: 15px;
  height: 15px;
}

.turned {
  transform: scaleX(-1);
}
</style>
