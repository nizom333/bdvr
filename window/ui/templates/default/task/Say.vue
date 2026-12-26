<script setup lang="ts">
import { ref } from 'vue'

/** Строка агенту. `say` отвечает, дошла ли: не дошедшее остаётся в поле. */
const props = defineProps<{ label: string; busy: boolean; say: (text: string) => Promise<boolean> }>()
const text = ref('')

async function send() {
  const said = text.value.trim()
  if (said && !props.busy && (await props.say(said))) text.value = ''
}
</script>

<template>
  <form @submit.prevent="send">
    <input v-model="text" type="text" :placeholder="label" :aria-label="label" :disabled="busy" autocomplete="off" />
    <span aria-hidden="true">↵</span>
  </form>
</template>

<style scoped>
form {
  display: flex;
  flex: none;
  align-items: center;
  gap: 8px;
  height: 34px;
  padding: 0 10px;
  border-radius: var(--radius);
  background: var(--panel-strong);
  color: var(--text-dim);
}

form:focus-within {
  box-shadow: inset 0 0 0 1.5px var(--agent);
}

input {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--text);
  font: inherit;
}

input::placeholder {
  color: var(--text-dim);
}
</style>
