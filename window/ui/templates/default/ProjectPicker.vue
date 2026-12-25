<script setup lang="ts">
import { computed } from 'vue'
import type { Project } from '../../core'
import Icon from './Icon.vue'
import Choice from './parts/Choice.vue'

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
  return all.map((p) => ({ value: p.path, label: twice(p.name) ? `${p.name} — ${p.parent}` : p.name }))
})
</script>

<template>
  <div class="picker">
    <Choice kind="clear" :value="path" :options="names" :label="label" @pick="$emit('pick', $event)">
      <template #default="{ current }">
        <span class="dot" :class="tone"></span>
        <span class="name">{{ current }}</span>
        <Icon class="more" name="chevrons" />
      </template>
    </Choice>
  </div>
</template>

<style scoped>
.picker {
  display: grid;
}

.picker :deep(button) {
  height: 30px;
  padding: 0 8px;
  border-radius: var(--radius);
  font-size: 13px;
  font-weight: 600;
  text-align: left;
}

.dot {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2.5px;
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

.more {
  width: 13px;
  height: 13px;
  color: var(--text-dim);
}

.compact .picker :deep(button) {
  justify-content: center;
  padding: 0;
}

.compact .name,
.compact .more {
  display: none;
}
</style>
