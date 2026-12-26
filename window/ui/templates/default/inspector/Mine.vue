<script setup lang="ts">
import { computed } from 'vue'
import type { Demand, Row } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { now } from '../now'
import Tile from '../parts/Tile.vue'
import { useTell } from './tell'

/** «Делаю сам»: где копия задачи, что показала проверка сохранённого и как сдать работу. */
const props = defineProps<{ issue: string; mine: NonNullable<Row['mine']>; path: string; words: Words; tell: (what: Demand) => Promise<void> }>()

const { busy, trouble, tell } = useTell(props.words)
const send = (what: Demand) => tell(() => props.tell(what))
const copy = () => tell(() => navigator.clipboard.writeText(`${props.path}/${props.mine.folder}`))
const since = computed(() => Math.max(0, Math.floor((now.value - Date.parse(props.mine.since)) / 60000)))
const check = computed(() => (props.mine.passed === null ? 'wait' : props.mine.passed ? 'passed' : 'failed'))
</script>

<template>
  <div class="yours">
    <section class="you">
      <div class="head">
        <Tile size="large" tone="ink" name="self" />
        <p>
          <strong>{{ words.mine.head }}</strong>
          <span>{{ words.minutes(since) }}</span>
        </p>
      </div>
      <template v-if="mine.folder">
        <p class="small">{{ words.mine.ready }}<code>{{ mine.folder }}</code></p>
        <div class="pair">
          <button type="button" class="go" :disabled="busy" @pointerdown="press" @click="send({ do: 'folder', issue })">{{ words.mine.open }}</button>
          <button type="button" class="second" :disabled="busy" @pointerdown="press" @click="copy">{{ words.mine.copy }}</button>
        </div>
      </template>
      <p v-else-if="!mine.flaw" class="small">{{ words.mine.preparing }}</p>
    </section>
    <p v-if="mine.flaw" class="flaw" role="status">{{ mine.flaw }}</p>
    <template v-if="mine.folder">
      <h3>{{ words.mine.watch }}</h3>
      <p class="check" role="status">
        <Icon :name="mine.passed === null ? 'clock' : mine.passed ? 'done' : 'fail'" />{{ words.mine.checks[check] }}
      </p>
      <pre v-if="mine.tail && !mine.passed">{{ mine.tail }}</pre>
      <button type="button" class="go" :disabled="busy" @pointerdown="press" @click="send({ do: 'submit', issue })">{{ words.mine.submit }}</button>
    </template>
    <button type="button" class="second" :disabled="busy" @pointerdown="press" @click="send({ do: 'mode', issues: [issue], mode: 'rule' })">
      <Icon name="model" />{{ words.mine.give }}
    </button>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
    <p class="small dim">{{ words.mine.foot }}</p>
  </div>
</template>

<style scoped src="./you.css"></style>

<style scoped>
.yours {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.you {
  background: var(--you-soft);
}

.small {
  font-size: var(--small);
  line-height: 15px;
}

.dim {
  color: var(--text-dim);
}

code {
  display: block;
  overflow-wrap: anywhere;
  font-family: var(--mono);
  user-select: text;
  -webkit-user-select: text;
}

.pair {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

.pair button {
  min-height: 24px;
  padding: 0 9px;
  font-size: 12px;
}

.go {
  background: var(--program);
  color: var(--program-on);
}

.second {
  background: var(--panel-strong);
  color: var(--text);
}

h3 {
  margin: 4px 0 0;
  font-size: 13px;
  font-weight: 600;
}

.check {
  display: flex;
  align-items: center;
  gap: 8px;
}

.check svg {
  flex: none;
  width: 14px;
  height: 14px;
}

pre {
  max-height: 160px;
  margin: 0;
  overflow: auto;
  font-family: var(--mono);
  font-size: var(--small);
  white-space: pre-wrap;
  user-select: text;
  -webkit-user-select: text;
}

.flaw {
  color: var(--you-text);
}
</style>
