<script setup lang="ts">
import { computed, ref } from 'vue'
import { minutes, type Card, type View } from '../../core'
import type { Words } from '../../words'
import Ask from './Ask.vue'
import Command from './Command.vue'
import Icon from './Icon.vue'
import { now } from './now'

const props = defineProps<{
  card: Card
  view: View
  words: Words
  send: (issue: string, text: string) => Promise<void>
  copy: (session: null) => Promise<void>
}>()

/** Вопрос на карточке: тот же заголовок, спрошенный заново, — уже другой вопрос. */
const question = computed(() => props.card.ask && `${props.card.ask.since} ${props.card.ask.title}`)
/** Вопрос, на который отсюда уже ответили. */
const answered = ref<string>()
// Пока снимок с доски не дошёл, об ответе знает только страница.
const sent = computed(() => props.card.sent || (answered.value !== undefined && (!question.value || question.value === answered.value)))
// Очередь есть, а вести её некому: карточка задачи из этой очереди говорит, чем продолжить.
const stopped = computed(() => (props.card.step !== null || props.card.ask ? props.view.resume : null))

async function send(text: string) {
  const asked = question.value
  await props.send(props.card.id, text)
  answered.value = asked ?? undefined
}
</script>

<template>
  <section v-if="card.ask && !sent" class="you">
    <div class="head">
      <span class="chip"><Icon name="question" /></span>
      <p>
        <strong>{{ card.ask.answers ? words.asks : words.needsYou }}</strong>
        <span v-if="card.time_here">{{ words.waitsFor(words.minutes(minutes(card.time_here, now))) }}</span>
      </p>
    </div>
    <h3>{{ card.ask.title }}</h3>
    <p v-if="card.ask.details" class="details">{{ card.ask.details }}</p>
    <Ask :key="question ?? ''" :ask="card.ask" :words="words" :send="send" />
    <p v-if="view.running" class="foot">{{ words.others }}</p>
  </section>
  <p v-if="sent" class="note" role="status"><Icon name="check" />{{ words.sent }}</p>
  <section v-if="stopped" class="note stopped">
    <p>{{ words.notLed }}</p>
    <Command :command="stopped" :words="words" :copy="() => copy(null)" />
    <p v-if="card.sent">{{ words.keptAnswer }}</p>
  </section>
</template>

<style scoped>
.you {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  border-radius: 12px;
  background: var(--you);
  color: var(--you-on);
}

.head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.head p {
  display: grid;
}

.chip {
  display: grid;
  place-items: center;
  flex: none;
  width: 32px;
  height: 32px;
  border-radius: var(--radius);
  background: var(--you-on);
  color: var(--you);
}

h3 {
  margin: 0;
  font-size: 16px;
  line-height: 20px;
}

h3,
.details {
  white-space: pre-line;
  user-select: text;
  -webkit-user-select: text;
}

/* Длинное объяснение не уводит поле ответа за край. */
.details {
  max-height: 160px;
  overflow: auto;
}

.foot {
  font-size: var(--small);
}

.note {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--panel-strong);
  font-weight: 500;
}

.stopped {
  flex-direction: column;
  align-items: stretch;
  font-weight: 400;
}
</style>
