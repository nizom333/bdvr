<script setup lang="ts">
import { ref } from 'vue'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import type { Model } from './draft'

/** Что будет записано и ещё правится: критерии и файлы задачи, а у большой работы — её задачи. */
const { d } = defineProps<{ d: Model; words: Words }>()
const next = ref('')

function add() {
  if (!next.value.trim()) return
  d.fields.criteria.push(next.value.trim())
  next.value = ''
}
</script>

<template>
  <div v-if="d.kind === 'big'" class="list">
    <h2 v-if="d.parts.length">{{ words.create.parts }}</h2>
    <section v-for="(part, i) in d.parts" :key="i" class="part" :aria-label="words.create.part(i + 1)">
      <p class="row">
        <b>{{ i + 1 }}</b>
        <input v-model="part.title" class="name" :aria-label="`${words.create.part(i + 1)}: ${words.create.name}`" />
        <small v-if="part.after.length">{{ words.create.after(part.after.map((a) => a + 1).join(', ')) }}</small>
        <button type="button" class="remove" :aria-label="words.create.remove(part.title)" @click="d.drop(i)"><Icon name="close" /></button>
      </p>
      <textarea v-model="part.what" :aria-label="`${words.create.part(i + 1)}: ${words.create.details}`"></textarea>
      <p v-for="(_, c) in part.criteria" :key="c" class="row">
        <input v-model="part.criteria[c]" :aria-label="`${words.create.part(i + 1)}: ${words.create.criterion} ${c + 1}`" />
        <button type="button" class="remove" :aria-label="words.create.remove(part.criteria[c]!)" @click="part.criteria.splice(c, 1)"><Icon name="close" /></button>
      </p>
    </section>
  </div>
  <div v-else class="list">
    <h2>{{ words.create.ready }}</h2>
    <p v-for="(_, i) in d.fields.criteria" :key="i" class="row">
      <input v-model="d.fields.criteria[i]" :aria-label="`${words.create.criterion} ${i + 1}`" />
      <button type="button" class="remove" :aria-label="words.create.remove(d.fields.criteria[i]!)" @click="d.fields.criteria.splice(i, 1)"><Icon name="close" /></button>
    </p>
    <p class="row own">
      <Icon name="plus" />
      <input v-model="next" :aria-label="words.create.ownCriterion" :placeholder="words.create.ownCriterion" @keydown.enter="add" @blur="add" />
    </p>
    <template v-if="d.fields.files.length">
      <h2>{{ words.create.files }}</h2>
      <p v-for="(file, i) in d.fields.files" :key="file" class="row">
        <code>{{ file }}</code>
        <button type="button" class="remove" :aria-label="words.create.remove(file)" @click="d.fields.files.splice(i, 1)"><Icon name="close" /></button>
      </p>
    </template>
  </div>
</template>

<style scoped>
.list,
.part {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.part + .part {
  margin-top: 8px;
}

h2 {
  margin-top: 8px;
  font-size: 15px;
  font-weight: 600;
}

.row {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
  padding: 0 8px 0 11px;
  border-radius: 10px;
  background: var(--panel);
}

input,
textarea,
code {
  flex: 1;
  min-width: 0;
  border: 0;
  background: none;
  color: var(--text);
  font: inherit;
}

textarea {
  min-height: 44px;
  padding: 6px 11px;
  border-radius: 10px;
  background: var(--panel);
  resize: vertical;
}

code {
  overflow-wrap: anywhere;
}

.name {
  font-weight: 600;
}

small {
  color: var(--text-dim);
  font-size: var(--small);
}

.own svg {
  width: 14px;
  height: 14px;
  color: var(--text-dim);
}

.remove {
  display: grid;
  place-items: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: none;
  color: var(--text-dim);
}

.remove:hover {
  background: var(--wash);
}

.remove svg {
  width: 12px;
  height: 12px;
}
</style>
