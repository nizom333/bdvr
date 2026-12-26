<script setup lang="ts">
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import Attachments from './Attachments.vue'
import type { Model } from './draft'
import Proposed from './Proposed.vue'

/** Левая колонка: что сделать и что к этому приложено. */
defineProps<{ d: Model; words: Words }>()
defineEmits<{ open: [id: string] }>()
</script>

<template>
  <div class="fields">
    <input v-model="d.fields.title" class="title" :aria-label="d.kind === 'bug' ? words.create.broken : words.create.name" :placeholder="d.kind === 'bug' ? words.create.broken : words.create.name" />
    <p v-if="d.check.alike" class="alike" role="status">
      <span>{{ words.create.alike(`${d.check.alike.id} «${d.check.alike.title}»`, d.check.alike.done) }}</span>
      <Button small @click="$emit('open', d.check.alike.id)">{{ words.create.openAlike }}</Button>
    </p>
    <textarea v-if="d.kind !== 'bug'" v-model="d.fields.details" :aria-label="words.create.details" :placeholder="words.create.details"></textarea>
    <div v-if="d.kind !== 'bug'" class="enough">
      <span>{{ d.kind === 'big' ? words.create.enoughBig : words.create.enough }}</span>
      <Button kind="agent" :disabled="!d.fields.title.trim() || !!d.busy" @click="d.kind === 'big' ? d.slice() : d.fill()">
        <Icon name="model" />{{ d.busy === 'ask' ? words.create.filling : d.kind === 'big' ? words.create.slice : words.create.fill }}
      </Button>
    </div>
    <p v-if="d.trouble" class="trouble" role="alert">{{ d.trouble }}</p>
    <Proposed v-if="d.kind !== 'bug'" :d="d" :words="words" />
    <Attachments :d="d" :words="words" />
  </div>
</template>

<style scoped>
.fields {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
  max-width: 720px;
}

input,
textarea {
  width: 100%;
  border: 0;
  color: var(--text);
  font: inherit;
}

.title {
  padding: 0;
  background: none;
  font-size: 22px;
  font-weight: 600;
  line-height: 28px;
}

textarea {
  flex: none;
  height: 80px;
  padding: 10px 12px;
  border-radius: 10px;
  background: var(--panel);
  line-height: 20px;
  resize: none;
}

.enough {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 46px;
  padding: 8px 9px 8px 14px;
  border-radius: 10px;
  background: var(--agent-soft);
}

.enough span,
.alike span {
  flex: 1;
}

.enough svg {
  width: 14px;
  height: 14px;
}

.alike {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 9px 8px 14px;
  border-radius: 10px;
  background: var(--you-soft);
}

.trouble {
  color: var(--you-text);
}
</style>
