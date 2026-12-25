<script setup lang="ts">
import type { Core, Demand } from '../../../core'
import type { Words } from '../../../words'
import Command from '../Command.vue'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import { useTell } from './tell'

/** Кнопки сессии; `resume` — очередь никто не ведёт: чем продолжить. */
const props = defineProps<{
  session: string | null
  resume: string | null
  system: Core['system']
  words: Words
  tell: (what: Demand) => Promise<void>
  copy: (session: string | null) => Promise<void>
}>()
const { busy, trouble, tell } = useTell(props.words)
</script>

<template>
  <section v-if="resume" class="stopped">
    <p>{{ words.notLed }}</p>
    <Command :command="resume" :words="words" :copy="() => copy(null)" />
  </section>
  <section v-if="session">
    <p class="buttons">
      <Button v-if="system === 'mac'" kind="black" :disabled="busy" @click="tell(() => props.tell({ do: 'open', session: session! }))">
        <Icon name="session" />{{ words.openSession }}
      </Button>
      <Button :disabled="busy" @click="tell(() => copy(session))">{{ words.copyCommand }}</Button>
    </p>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
  </section>
</template>

<style scoped>
.stopped {
  display: grid;
  gap: 8px;
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--panel-strong);
}

.buttons {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

/* Поля уже обычных: обе кнопки должны встать в одну строку панели в 328. */
.buttons button {
  gap: 6px;
  padding-inline: 7px;
}

svg {
  width: 14px;
  height: 14px;
}
</style>
