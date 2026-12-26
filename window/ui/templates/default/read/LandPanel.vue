<script setup lang="ts">
import { onMounted, ref, useTemplateRef, watch } from 'vue'
import type { Core, Demand, Land, Road } from '../../../core'
import { slide } from '../../../motion'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Edge from '../inspector/Edge.vue'
import { useTell } from '../inspector/tell'
import LandCard from './LandCard.vue'
import LandSteps from './LandSteps.vue'
import type { Shown } from './review'

/** Инспектор эпика или группы, что ждут «Влить». */
const props = defineProps<{ land: Land; road: Road; shown: Shown; words: Words; core: Core; path: string; arrive: boolean; tell: (what: Demand) => Promise<void> }>()
const width = defineModel<number>('width', { required: true })
const emit = defineEmits<{ hide: []; changes: [from: DOMRect, file?: string] }>()

const root = useTemplateRef('root')
const { busy, trouble, tell: run } = useTell(props.words)
const sent = ref(false)
watch(() => `${props.land.id} ${props.land.since}`, () => ((sent.value = false), (trouble.value = '')))

async function send(what: Demand) {
  if (await run(() => props.tell(what))) sent.value = true
  else props.shown.load()
}
onMounted(() => props.arrive && slide(root.value!))
</script>

<template>
  <aside ref="root" class="card" :aria-label="words.inspector">
    <Edge v-model="width" :label="words.resize" />
    <header>
      <p class="number">{{ words.read.whole }}</p>
      <span></span>
      <button type="button" class="hide" :aria-label="words.hide" @click="emit('hide')"><Icon name="inspector" /></button>
      <h2>{{ land.title }}</h2>
    </header>
    <p v-if="sent" class="note" role="status"><Icon name="done" />{{ words.sent }}</p>
    <LandCard v-else v-bind="{ land, shown, words, core, path, busy, trouble }" @send="send" @changes="(from, file) => emit('changes', from, file)" />
    <LandSteps :road="road" :words="words" />
  </aside>
</template>

<style scoped src="../inspector/panel.css"></style>
