<script setup lang="ts">
import { ref, watch } from 'vue'
import { refused, type Words } from '../../words'
import Button from './parts/Button.vue'
import Icon from './Icon.vue'

/** Команду видно целиком; без неё — одна кнопка с подписью `label`. */
const props = defineProps<{ command?: string; label?: string; words: Words; copy: () => Promise<void> }>()
const copied = ref(false)
const trouble = ref('')
watch(
  () => props.command,
  () => (copied.value = false),
)

async function take() {
  trouble.value = ''
  try {
    await props.copy()
    copied.value = true
  } catch (e) {
    trouble.value = refused(props.words, e)
  }
}
</script>

<template>
  <div class="command">
    <code v-if="command">{{ command }}</code>
    <Button :title="words.copy" :aria-label="copied ? words.copied : (label ?? words.copy)" @click="take">
      <Icon :name="copied ? 'done' : 'copy'" />
      <template v-if="label">{{ copied ? words.copied : label }}</template>
    </Button>
    <p v-if="trouble">{{ trouble }}</p>
  </div>
</template>

<style scoped>
.command {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  min-width: 0;
}

code {
  flex: 1;
  min-width: 0;
  max-width: 320px;
  padding: 4px 8px;
  border-radius: var(--radius);
  background: var(--page);
  color: var(--text);
  font: var(--small) / 20px ui-monospace, Menlo, Consolas, monospace;
  user-select: text;
  -webkit-user-select: text;
}

p {
  flex-basis: 100%;
}
</style>
