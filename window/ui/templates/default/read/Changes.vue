<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue'
import type { Before, Core, ReviewFile } from '../../../core'
import { refused, type Words } from '../../../words'
import Icon from '../Icon.vue'
import Button from '../parts/Button.vue'
import FileDiff from './FileDiff.vue'
import FileList from './FileList.vue'
import type { Shown } from './review'
import Sheet from './Sheet.vue'

/** Лист изменений поверх окна: сначала места, что читать самому; «Влить» — после них. */
const props = defineProps<{
  core: Core
  words: Words
  path: string
  shown: Shown
  title: string
  /** Есть, когда задача или эпик ждут «Влить». */
  land: { since: string | null; before: Before } | null
  /** С какого файла начать. */
  first?: string
  /** Откуда вырос: туда и уходит. */
  from: DOMRect
}>()
const emit = defineEmits<{ close: [] }>()

const sheet = useTemplateRef('sheet')
const picked = ref(props.first)
const trouble = ref('')
const busy = ref(false)

const files = computed(() => props.shown.review?.files ?? [])
const file = computed(() => files.value.find((f) => f.path === picked.value) ?? files.value[0])
const others = computed(() => files.value.filter((f) => !f.place))
watch(file, (now) => (picked.value = now?.path), { immediate: true })

/** Первая изменённая строка: с неё открывает редактор. */
const line = computed(() => Number(file.value?.place?.lines?.split('-')[0]) || 1)

async function act(what: () => Promise<void>) {
  if (busy.value) return false
  busy.value = true
  trouble.value = ''
  try {
    await what()
    return true
  } catch (e) {
    trouble.value = refused(props.words, e)
    return false
  } finally {
    busy.value = false
  }
}

async function read(of: ReviewFile) {
  if (!(await act(() => props.core.act(props.path, { do: 'read', key: of.key })))) return
  await props.shown.load()
  picked.value = props.shown.places.find((f) => !f.read)?.path ?? of.path
}

async function land() {
  const review = props.shown.review!
  const what = { do: 'land' as const, issue: props.shown.issue!, tip: review.tip, since: props.land!.since }
  if (await act(() => props.core.act(props.path, what))) close()
  // Отказ из-за сменившегося кода: на листе должен быть нынешний.
  else props.shown.load()
}

const open = () => act(() => props.core.openFile(props.path, props.shown.issue!, file.value!.path, line.value))

const close = () => sheet.value?.shut()
</script>

<template>
  <Sheet ref="sheet" :title="title" :close="words.read.close" :from="from" @close="emit('close')">
    <template #action>
      <Button v-if="shown.review?.editor && file && file.kind !== 'deleted'" small :disabled="busy" @click="open">
        <Icon name="code" />{{ words.read.open(shown.review.editor) }}
      </Button>
    </template>
    <div class="body">
      <FileList :places="shown.places" :others="others" :current="file?.path" :words="words" @pick="picked = $event" />
      <section v-if="file">
        <p class="path">
          <span>{{ file.path }}{{ file.kind === 'changed' ? '' : `, ${words.read.kinds[file.kind]}` }}</span>
          <Button v-if="file.place && !file.read" small :disabled="busy" @click="read(file)">{{ words.read.did }}</Button>
          <span v-else-if="file.place" class="done">{{ words.read.done }}</span>
        </p>
        <FileDiff v-bind="{ core, words, path }" :issue="shown.issue!" :file="file.path" :tip="shown.review!.tip" />
      </section>
      <section v-else>
        <p class="path" role="status">{{ shown.trouble || words.read.loading }}</p>
      </section>
    </div>
    <footer v-if="land">
      <span :role="trouble ? 'alert' : undefined">{{ trouble || (shown.review ? words.read.left(shown.unread) : '') }}</span>
      <Button kind="black" :disabled="busy || !shown.review || shown.unread > 0" @click="land"><Icon name="done" />{{ words.pass[props.land!.before] }}</Button>
    </footer>
    <p v-else-if="trouble" role="alert">{{ trouble }}</p>
  </Sheet>
</template>

<style scoped>
.body {
  display: flex;
  flex: 1;
  min-height: 0;
}

section {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.path {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 40px;
  padding: 5px 10px 5px 16px;
  color: var(--text-dim);
  font-family: var(--mono);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.path .done {
  flex: none;
  font-family: system-ui;
}

footer {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 53px;
  padding: 8px 12px 8px 16px;
  border-top: 1px solid var(--line);
  color: var(--text-dim);
}

</style>
