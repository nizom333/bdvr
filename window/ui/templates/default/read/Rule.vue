<script setup lang="ts">
import { ref, watch } from 'vue'
import type { Core, Dropped } from '../../../core'
import { refused, type Words } from '../../../words'

/** Какое правило остановило и «Больше не останавливать здесь»: говорит, что изменилось и как вернуть. */
const props = defineProps<{ rule: 'ask' | 'risky' | 'label'; issue: string; path: string; core: Core; words: Words }>()
const said = ref('')
const busy = ref(false)
watch(() => props.issue, () => (said.value = ''))

const command = (project: boolean) => `bdvr config set git.land ask${project ? ' --project' : ''}`
function told(what: Dropped) {
  const words = props.words.read.dropped
  if (what.rule !== 'land') return words[what.rule]
  const commands = [what.project && command(true), what.person && command(false)].filter(Boolean)
  return words.land(commands.join(', '))
}

async function never() {
  if (busy.value) return
  busy.value = true
  try {
    said.value = told(await props.core.neverHere(props.path, props.issue))
  } catch (e) {
    said.value = refused(props.words, e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <p v-if="said" role="status">{{ said }}</p>
  <p v-else>
    {{ words.read.rule(words.read.rules[rule]) }}
    <button type="button" :disabled="busy" @click="never">{{ words.read.never }}</button>
  </p>
</template>

<style scoped>
p {
  font-size: var(--small);
  line-height: 15px;
  user-select: text;
  -webkit-user-select: text;
}

button {
  padding: 0;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  font-weight: 500;
  text-decoration: underline;
  text-underline-offset: 3px;
}

button:focus-visible {
  outline: 2px solid var(--text-dim);
}
</style>
