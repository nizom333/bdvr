<script setup lang="ts">
import { ref } from 'vue'
import type { Card } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import Tile from '../parts/Tile.vue'
import { sign } from '../sign'

/** Чья сессия и что с ней можно сделать; `window` — отдельным окном. */
const props = defineProps<{ card: Card; words: Words; mode: 'split' | 'full' | 'window'; copy: () => Promise<boolean> }>()
defineEmits<{ popout: []; popin: []; full: [on: boolean]; close: [] }>()

const copied = ref(false)
async function take() {
  if (!(await props.copy())) return
  copied.value = true
  setTimeout(() => (copied.value = false), 2000)
}
</script>

<template>
  <div class="head" :class="mode">
    <Tile v-bind="{ name: sign(card).icon, tone: sign(card).tone }" />
    <p class="named">
      <strong v-if="mode !== 'window'">{{ card.title }}</strong>
      <span>{{ words.session.about(mode === 'window' ? null : card.number, card.model ?? card.planned.model, card.words) }}</span>
    </p>
    <Button v-if="card.session" @click="take"><Icon :name="copied ? 'done' : 'copy'" /><span class="label">{{ copied ? words.copied : words.copyCommand }}</span></Button>
    <Button v-if="mode === 'window'" @click="$emit('popin')"><Icon name="sidebar" /><span class="label">{{ words.session.popin }}</span></Button>
    <template v-else>
      <Button :aria-keyshortcuts="'Meta+Shift+T'" @click="$emit('popout')"><Icon name="window" /><span class="label">{{ words.session.popout }}</span></Button>
      <Button :aria-keyshortcuts="'Meta+Shift+Enter'" @click="$emit('full', mode === 'split')">
        <Icon :name="mode === 'full' ? 'sidebar' : 'expand'" /><span class="label">{{ mode === 'full' ? words.session.list : words.session.full }}</span>
      </Button>
      <Button kind="clear" class="close" :aria-label="words.session.close" @click="$emit('close')"><Icon name="close" /></Button>
    </template>
  </div>
</template>

<style scoped>
.head {
  display: flex;
  flex: none;
  align-items: center;
  gap: 4px 10px;
  min-height: 50px;
  padding: 8px 7px 6px 12px;
  container-type: inline-size;
}

.window {
  min-height: 44px;
  padding: 6px 8px 8px 14px;
}

.named {
  display: grid;
  flex: 1;
  min-width: 120px;
  line-height: 18px;
}

.named > * {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

strong {
  font-size: 14px;
  font-weight: 600;
}

.named span {
  color: var(--text-dim);
  font-size: var(--small);
  line-height: 15px;
}

.window .named span {
  font-size: 13px;
}

button {
  gap: 6px;
  margin-left: 0;
}

.close {
  width: 28px;
  padding: 0;
}

svg {
  width: 14px;
  height: 14px;
}

/* Узкой панели подписи не по ширине: остаются значки, имя для VoiceOver не меняется. */
@container (max-width: 660px) {
  .label {
    position: absolute;
    overflow: hidden;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
    white-space: nowrap;
  }
}
</style>
