<script setup lang="ts">
import { computed, nextTick, provide, useTemplateRef, watch } from 'vue'
import type { Card, Core, Popped, View } from '../../../core'
import { grow } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { useTell } from '../inspector/tell'
import { OpenSession } from '../session/inject'
import Doing from './Doing.vue'
import Say from './Say.vue'
import Side from './Side.vue'

/** Задача в своём окне. */
const props = defineProps<{ card: Card; view: View; words: Words; core: Core; popped: Popped }>()
const { busy, trouble, tell } = useTell(props.words)
const root = useTemplateRef('root')
const ask = computed(() => (props.card.ask?.answers && !props.card.sent ? props.card.ask : null))
/** Влитой задаче писать некому, а на вопрос отвечают и без живой сессии. */
const writable = computed(() => props.card.mark !== 'done' && (!!ask.value || !!props.card.session))

provide(OpenSession, () => void props.core.popout({ path: props.popped.path, issue: props.card.id }, props.words.session.title(props.card.number, props.card.title)))

/** Ответ на вопрос — то же поручение, что из карточки. */
const say = (text: string) =>
  tell(() => {
    const { path } = props.popped
    if (!ask.value) return props.core.say(path, props.card.session!, text)
    const option = /^[1-9]$/.test(text) ? ask.value.options[Number(text) - 1] : undefined
    return props.core.act(path, { do: 'answer', issue: props.card.id, text: option ?? text })
  })

// Растёт из карточки, по которой щёлкнули: её место на экране переводится в точки этого окна.
watch(
  root,
  () => {
    const [x, y, width, height] = props.popped.from ?? []
    if (x === undefined) return
    const [left, top] = [x - window.screenX, y! - window.screenY]
    void nextTick(() => grow(root.value!, { left, top, right: left + width!, bottom: top + height! }, 'window'))
  },
  { once: true },
)
</script>

<template>
  <div ref="root" class="task">
    <div class="main">
      <div class="scroll">
        <section v-if="card.criteria.length">
          <h2>{{ words.taskWindow.ready }}</h2>
          <ul>
            <li v-for="(one, i) in card.criteria" :key="i">
              <Icon v-if="card.mark === 'done'" name="done" /><i v-else aria-hidden="true"></i>{{ one }}
            </li>
          </ul>
        </section>
        <Doing v-if="card.doing.length" :doing="card.doing" :words="words" />
      </div>
      <p v-if="ask" class="ask"><Icon name="ask" />{{ ask.title }}</p>
      <p v-if="card.sent" class="note" role="status">{{ words.sent }}</p>
      <p v-if="trouble" class="note" role="alert">{{ trouble }}</p>
      <Say v-if="writable" :key="card.id" :label="ask ? words.session.answer : words.taskWindow.write" :busy="busy" :say="say" />
    </div>
    <Side :card="card" :view="view" :words="words" :core="core" :path="popped.path" />
  </div>
</template>

<style scoped>
.task {
  display: flex;
  flex: 1;
  gap: 16px;
  min-height: 0;
  padding: 4px 8px 8px 16px;
}

.main {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}

.scroll {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 24px;
  min-height: 0;
  overflow-y: auto;
}

h2 {
  margin: 0 0 8px;
  font-size: 15px;
  line-height: 20px;
}

li {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-height: 24px;
  line-height: 18px;
  user-select: text;
  -webkit-user-select: text;
}

li i,
li svg {
  flex: none;
  align-self: flex-start;
  width: 14px;
  height: 14px;
  margin-top: 2px;
}

li i {
  position: relative;
}

li i::before {
  content: '';
  position: absolute;
  inset: 3px;
  border-radius: 2.5px;
  box-shadow: inset 0 0 0 1.5px var(--text-dim);
}

.ask {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 11px;
  border-radius: var(--radius);
  background: var(--you-soft);
  color: var(--you-text);
  font-weight: 500;
}

.ask svg {
  width: 14px;
  height: 14px;
}

.note {
  color: var(--text-dim);
}

p {
  margin: 0;
}
</style>
