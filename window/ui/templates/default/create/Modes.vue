<script setup lang="ts">
import type { Words } from '../../../words'
import Icon from '../Icon.vue'

/** «Сама» или «С остановкой»: других режимов в bdvr нет. */
defineProps<{ stop: boolean; words: Words }>()
defineEmits<{ pick: [stop: boolean] }>()

const modes = ['auto', 'stop'] as const
</script>

<template>
  <div>
    <h2>{{ words.mode }}</h2>
    <div class="modes" role="radiogroup" :aria-label="words.mode">
      <button v-for="mode in modes" :key="mode" type="button" role="radio" :aria-checked="stop === (mode === 'stop')" @click="$emit('pick', mode === 'stop')">
        <Icon :name="mode" />
        <span>{{ words.modes[mode] }}</span>
        <span class="dots" :class="{ stops: mode === 'stop' }" aria-hidden="true"></span>
      </button>
    </div>
    <p>{{ words.create.modeHint[stop ? 'stop' : 'auto'] }}</p>
  </div>
</template>

<style scoped>
h2 {
  font-size: inherit;
  font-weight: 600;
}

.modes {
  display: flex;
  flex-direction: column;
  gap: 3px;
  margin-top: 8px;
}

button {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 34px;
  padding: 0 12px;
  border: 0;
  border-radius: var(--radius);
  background: var(--raised);
  color: var(--text);
  font: inherit;
  font-weight: 500;
}

button[aria-checked='true'] {
  background: var(--program);
  color: var(--program-on);
}

button > span:not(.dots) {
  flex: 1;
  text-align: left;
}

svg {
  width: 14px;
  height: 14px;
}

.dots {
  position: relative;
  width: 85px;
  border-top: 2px dotted currentColor;
  opacity: 0.8;
}

.stops::after {
  position: absolute;
  top: -7px;
  right: 19px;
  width: 3px;
  height: 12px;
  border-radius: 2px;
  background: var(--you);
  content: '';
}

p {
  margin-top: 10px;
  line-height: 18px;
}
</style>
