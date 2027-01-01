<script setup lang="ts">
import type { Before, Core } from '../../../core'
import { press } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Places from './Places.vue'
import Rule from './Rule.vue'
import type { Shown } from './review'

/** Задача на остановке: места, кнопка, что пускает дальше, и правило. В слоте — поле замечания. */
const props = defineProps<{ issue: string; path: string; allowed: boolean; before: Before; busy: boolean; shown: Shown; words: Words; core: Core }>()
const emit = defineEmits<{ land: []; changes: [from: DOMRect, file?: string] }>()
const changes = (e: MouseEvent) => emit('changes', (e.currentTarget as HTMLElement).getBoundingClientRect())
</script>

<template>
  <Places v-if="shown.places.length" :places="shown.places" :words="words" @open="(file, from) => emit('changes', from, file)" />
  <p v-if="shown.trouble" role="alert">{{ shown.trouble }}</p>
  <slot />
  <p class="row">
    <button type="button" class="see" @pointerdown="press" @click="changes"><Icon name="diff" />{{ words.seeChanges }}</button>
    <button type="button" class="land" :disabled="busy || !props.allowed || !shown.review || shown.unread > 0" @pointerdown="press" @click="emit('land')">
      <Icon name="done" />{{ busy ? words.sending : words.pass[props.before] }}
    </button>
  </p>
  <Rule rule="label" :issue="issue" :path="path" :core="core" :words="words" />
</template>

<style scoped src="./you.css"></style>
