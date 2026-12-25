<script setup lang="ts">
import { computed } from 'vue'
import type { Changes } from '../../../core'
import type { Words } from '../../../words'

/** Изменённые файлы: свёрнуто — самый большой и счёт по всем. */
const { changes } = defineProps<{ changes: Changes; words: Words; open: boolean }>()
defineEmits<{ toggle: [] }>()

const total = computed(() => ({
  added: changes.files.reduce((sum, f) => sum + f.added, 0),
  removed: changes.files.reduce((sum, f) => sum + f.removed, 0),
}))
</script>

<template>
  <section>
    <p>
      <code>{{ open ? words.files(changes.files.length) : changes.files[0]!.path }}</code>
      <button type="button" :aria-expanded="open" :aria-label="`${words.seeChanges}: +${total.added} −${total.removed}`" @click="$emit('toggle')">
        +{{ total.added }} −{{ total.removed }}
      </button>
    </p>
    <ul v-if="open">
      <li v-for="file in changes.files" :key="file.path">
        <code>{{ file.path }}</code>
        <span>+{{ file.added }} −{{ file.removed }}</span>
      </li>
    </ul>
  </section>
</template>

<style scoped>
p,
li {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 8px;
}

ul {
  max-height: 200px;
  overflow: auto;
}

code {
  min-width: 0;
  font-family: ui-monospace, Menlo, Consolas, monospace;
  font-size: 12px;
  user-select: text;
  -webkit-user-select: text;
}

button,
span {
  flex: none;
}

button {
  padding: 0;
  border: 0;
  background: none;
  color: var(--text);
  font: inherit;
  text-decoration: underline;
  text-underline-offset: 3px;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
