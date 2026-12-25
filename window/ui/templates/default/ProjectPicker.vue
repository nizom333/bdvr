<script setup lang="ts">
import { computed } from 'vue'
import type { Project } from '../../core'
import Icon from './Icon.vue'

const { projects, path, label, tone } = defineProps<{
  projects: Project[]
  path: string
  label: string
  tone: 'you' | 'agent' | 'idle'
}>()
defineEmits<{ pick: [path: string] }>()

// Одноимённые проекты различает папка над ними.
const names = computed(() => {
  const all = projects.map((p) => {
    const [name = p.path, parent] = p.path.split(/[\\/]/).reverse()
    return { path: p.path, name, parent }
  })
  const twice = (name: string) => all.filter((p) => p.name === name).length > 1
  return all.map((p) => ({ path: p.path, name: twice(p.name) ? `${p.name} — ${p.parent}` : p.name }))
})
const current = computed(() => names.value.find((p) => p.path === path)?.name)
</script>

<template>
  <div class="picker">
    <span class="dot" :class="tone"></span>
    <span class="name">{{ current }}</span>
    <Icon class="more" name="chevrons" />
    <select :value="path" :aria-label="label" @change="$emit('pick', ($event.target as HTMLSelectElement).value)">
      <option v-for="p in names" :key="p.path" :value="p.path">{{ p.name }}</option>
    </select>
  </div>
</template>

<style scoped>
.picker {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 32px;
  padding: 0 8px;
  border-radius: var(--radius);
  font-weight: 600;
}

.picker:hover {
  background: var(--hover);
}

.picker:focus-within {
  outline: 2px solid var(--text-dim);
}

.dot {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  background: var(--text-dim);
}

.you {
  background: var(--you);
}

.agent {
  background: var(--agent);
}

.name {
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

/* Список открывает сама система, а выглядит строка как в макете. */
select {
  position: absolute;
  inset: 0;
  width: 100%;
  opacity: 0;
}

@media (max-width: 900px) {
  .picker {
    justify-content: center;
    padding: 0;
  }

  .name,
  .more {
    display: none;
  }
}
</style>
