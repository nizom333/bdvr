<script setup lang="ts">
import { computed, shallowRef, useTemplateRef, watch } from 'vue'
import type { Core, DiffLine } from '../../../core'
import { refused, type Words } from '../../../words'

/** Строки изменённого файла. Код из файлов — только текстом. */
const props = defineProps<{ core: Core; words: Words; path: string; issue: string; file: string; tip: string }>()
/** Столько строк браузер считает разом: дальше края экрана куски не разбираются, и прокрутка ровная. */
const CHUNK = 100

const got = shallowRef<{ lines: DiffLine[]; cut: boolean }>()
const trouble = shallowRef('')
const root = useTemplateRef('root')
let asked = 0
watch(
  () => `${props.issue}\n${props.file}\n${props.tip}`,
  async () => {
    const turn = ++asked
    got.value = undefined
    trouble.value = ''
    try {
      const fresh = await props.core.diffLines(props.path, props.issue, props.file)
      if (turn !== asked) return
      got.value = fresh
      root.value?.scrollTo(0, 0)
    } catch (e) {
      if (turn === asked) trouble.value = refused(props.words, e)
    }
  },
  { immediate: true },
)
const chunks = computed(() => {
  const lines = got.value?.lines ?? []
  return Array.from({ length: Math.ceil(lines.length / CHUNK) }, (_, i) => lines.slice(i * CHUNK, (i + 1) * CHUNK))
})
const KINDS: Record<DiffLine['sign'], string> = { '@': 'hunk', '+': 'added', '-': 'removed', ' ': 'same' }
</script>

<template>
  <div ref="root" class="code" tabindex="0" role="region" :aria-label="words.read.changed(file)">
    <p v-if="trouble" role="alert">{{ trouble }}</p>
    <p v-else-if="!got">{{ words.read.loading }}</p>
    <p v-else-if="!got.lines.length">{{ words.read.noLines }}</p>
    <div v-for="(chunk, i) in chunks" :key="i" class="chunk">
      <div v-for="(line, at) in chunk" :key="at" class="line" :class="KINDS[line.sign]">
        <span class="number">{{ line.new ?? line.old }}</span>
        <span class="sign">{{ line.sign === '@' ? '⋯' : line.sign }}</span>
        <span class="text" data-code>{{ line.text }}</span>
      </div>
    </div>
    <p v-if="got?.cut">{{ words.read.cut }}</p>
  </div>
</template>

<style scoped>
.code {
  flex: 1;
  min-height: 0;
  overflow: auto;
  font-family: var(--mono);
  font-size: 12px;
  line-height: 20px;
  user-select: text;
  -webkit-user-select: text;
}

.chunk {
  min-width: max-content;
  content-visibility: auto;
  contain-intrinsic-size: auto 2000px;
}

.line {
  display: flex;
  height: 20px;
  white-space: pre;
}

.number {
  flex: none;
  width: 42px;
  padding-right: 9px;
  color: var(--text-dim);
  text-align: right;
  user-select: none;
  -webkit-user-select: none;
}

.sign {
  flex: none;
  width: 16px;
  color: var(--text-dim);
}

.text {
  flex: 1;
  padding-right: 12px;
  tab-size: 4;
}

.added {
  background: var(--agent-soft);
}

.added .sign {
  color: var(--agent-soft-text);
}

.removed {
  background: var(--you-soft);
}

.removed .sign {
  color: var(--you-text);
}

.hunk {
  color: var(--text-dim);
}

p {
  padding: 8px 14px;
  color: var(--text-dim);
  font-family: system-ui;
}
</style>
