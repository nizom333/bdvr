<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { minutes, type Core, type Demand, type Land } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { now } from '../now'
import Tile from '../parts/Tile.vue'
import Places from './Places.vue'
import Rule from './Rule.vue'
import type { Shown } from './review'

/** Оранжевая карточка остановки: места, замечание и «Влить». */
const props = defineProps<{ land: Land; shown: Shown; words: Words; core: Core; path: string; busy: boolean; trouble: string }>()
const emit = defineEmits<{ send: [what: Demand]; changes: [from: DOMRect, file?: string] }>()

const remark = ref('')
watch(() => props.land.id, () => (remark.value = ''))
const waits = computed(() => props.land.since && props.words.waitsFor(props.words.minutes(minutes({ secs: 0, since: props.land.since }, now.value))))
const changes = (e: MouseEvent) => emit('changes', (e.currentTarget as HTMLElement).getBoundingClientRect())
const tip = () => props.shown.review!.tip
const merge = () => emit('send', { do: 'land', issue: props.land.id, tip: tip(), since: props.land.since })
function back() {
  if (remark.value.trim() && props.shown.review) emit('send', { do: 'return', issue: props.land.id, tip: tip(), text: remark.value.trim() })
}
function enter(e: KeyboardEvent) {
  // Enter, что заканчивает набор иероглифа, не отправляет; с Shift — новая строка.
  if (e.isComposing || e.shiftKey) return
  e.preventDefault()
  back()
}
</script>

<template>
  <section class="you">
    <div class="head">
      <Tile size="large" tone="ink" name="branch" />
      <p>
        <strong>{{ words.read.stopBefore(land.base) }}</strong>
        <span v-if="waits">{{ waits }}</span>
      </p>
    </div>
    <h3>{{ words.read.ask(land.title, land.base) }}</h3>
    <p class="why">{{ land.why ?? words.read.passed }}</p>
    <Places v-if="shown.places.length" :places="shown.places" :words="words" @open="(file, from) => emit('changes', from, file)" />
    <form @submit.prevent="back">
      <textarea v-model="remark" rows="1" :placeholder="words.read.remarkWhole" :aria-label="words.read.remarkWhole" @keydown.enter="enter"></textarea>
      <button type="submit" class="send" :disabled="busy || !remark.trim() || !shown.review" @pointerdown="press">{{ busy ? words.sending : words.send }}</button>
    </form>
    <p class="row">
      <button type="button" class="see" @pointerdown="press" @click="changes"><Icon name="diff" />{{ words.seeChanges }}</button>
      <button type="button" class="land" :disabled="busy || !shown.review || shown.unread > 0" @pointerdown="press" @click="merge"><Icon name="done" />{{ words.read.landIn(land.base) }}</button>
    </p>
    <p v-if="trouble || shown.trouble" role="alert">{{ trouble || shown.trouble }}</p>
    <Rule :rule="land.rule" :issue="land.id" :path="path" :core="core" :words="words" />
  </section>
</template>

<style scoped src="./you.css"></style>
