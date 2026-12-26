<script setup lang="ts">
import { ref } from 'vue'

const props = defineProps<{ label: string; disabled: boolean }>()
const emit = defineEmits<{ say: [text: string] }>()
const text = ref('')

function send() {
  const said = text.value.trim()
  if (!said || props.disabled) return
  emit('say', said)
  text.value = ''
}
</script>

<template>
  <form @submit.prevent="send">
    <span aria-hidden="true">❯</span>
    <input v-model="text" type="text" :placeholder="label" :aria-label="label" :disabled="disabled" autocomplete="off" spellcheck="false" />
    <span aria-hidden="true">Enter</span>
  </form>
</template>

<style scoped>
form {
  display: flex;
  flex: none;
  align-items: center;
  gap: 9px;
  margin: 0 10px 10px;
  padding: 8px 11px;
  border-radius: 7px;
  background: var(--tty-field);
  box-shadow: inset 0 0 0 1px var(--tty-edge);
  color: var(--tty-dim);
  font: 12.5px/19px var(--mono);
}

form:focus-within {
  box-shadow: inset 0 0 0 1.5px var(--tty-agent);
}

input {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  outline: 0;
  background: none;
  color: var(--tty-text);
  caret-color: var(--tty-agent);
  font: inherit;
}

input::placeholder {
  color: var(--tty-dim);
}
</style>
