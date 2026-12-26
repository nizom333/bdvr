<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef } from 'vue'
import type { Core, Frame, Input, Run, Terminal } from '../../../core'
import { refused, type Words } from '../../../words'
import { paint } from './paint'

/** Один экран на одну сессию: другую сессию показывает новый, по `key`. */
const props = defineProps<{ core: Core; path: string; session: string; words: Words }>()

const HEIGHT = 19
const lines = shallowRef<Run[][]>([])
const cursor = shallowRef<[number, number] | null>(null)
const cols = ref(80)
const trouble = ref('')
const ended = shallowRef<Frame['ended']>(null)
const root = useTemplateRef('root')
const probe = useTemplateRef('probe')
let terminal: Terminal | undefined
let gone = false
let size = { rows: 24, cols: 80 }
let watched: ResizeObserver | undefined

const failed = (e: unknown) => (trouble.value = refused(props.words, e))
const send = (input: Input) => terminal?.input(input).catch(failed)

function measure() {
  const el = root.value!
  const width = probe.value!.getBoundingClientRect().width / 10
  if (!width || !el.clientHeight) return size
  const style = getComputedStyle(el)
  const inner = (side: number, a: string, b: string) => side - parseFloat(a) - parseFloat(b)
  return {
    rows: Math.max(2, Math.floor(inner(el.clientHeight, style.paddingTop, style.paddingBottom) / HEIGHT)),
    cols: Math.max(20, Math.floor(inner(el.clientWidth, style.paddingLeft, style.paddingRight) / width)),
  }
}

async function draw(frame: Frame) {
  const el = root.value
  const low = !el || el.scrollHeight - el.scrollTop - el.clientHeight < HEIGHT
  // Другой размер — прежние строки не в счёт.
  const fresh = frame.cols !== cols.value || frame.rows !== lines.value.length
  const next = fresh ? Array.from({ length: frame.rows }, (): Run[] => []) : [...lines.value]
  for (const [row, runs] of frame.lines) next[row] = runs
  lines.value = next
  cols.value = frame.cols
  cursor.value = frame.cursor
  ended.value = frame.ended
  await nextTick()
  if (low && root.value) root.value.scrollTop = root.value.scrollHeight
}

onMounted(async () => {
  size = measure()
  try {
    const opened = await props.core.terminal(props.path, props.session, size, draw)
    if (gone) return void opened.close()
    terminal = opened
  } catch (e) {
    return void failed(e)
  }
  if (typeof ResizeObserver === 'undefined') return
  watched = new ResizeObserver(() => {
    const now = measure()
    if (now.rows === size.rows && now.cols === size.cols) return
    size = now
    send({ do: 'resize', ...now })
  })
  watched.observe(root.value!)
})
onBeforeUnmount(() => {
  gone = true
  watched?.disconnect()
  void terminal?.close().catch(() => {})
})

function key(e: KeyboardEvent) {
  // Cmd — буферу и окну; на Windows ими же служат Ctrl+V и Ctrl+C по выделенному.
  if (e.metaKey || e.isComposing || ['Shift', 'Control', 'Alt', 'CapsLock', 'Dead'].includes(e.key)) return
  if (props.core.system !== 'mac' && e.ctrlKey && (e.code === 'KeyV' || (e.code === 'KeyC' && !window.getSelection()?.isCollapsed))) return
  e.preventDefault()
  e.stopPropagation()
  send({ do: 'key', key: e.key, shift: e.shiftKey, ctrl: e.ctrlKey, alt: e.altKey, meta: false })
}
function paste(e: ClipboardEvent) {
  const text = e.clipboardData?.getData('text/plain')
  if (!text) return
  e.preventDefault()
  send({ do: 'paste', text })
}
let turned = 0
function wheel(e: WheelEvent) {
  turned += e.deltaY
  const steps = Math.trunc(turned / HEIGHT)
  if (!steps) return
  turned -= steps * HEIGHT
  const row = (e.target as Element).closest<HTMLElement>('[data-row]')
  send({ do: 'wheel', steps: Math.max(-127, Math.min(127, -steps)), row: Number(row?.dataset.row ?? 0), col: 0 })
}

/** Сообщение агенту строкой под экраном: вставка и Enter. */
function say(text: string) {
  send({ do: 'paste', text })
  send({ do: 'key', key: 'Enter', shift: false, ctrl: false, alt: false, meta: false })
}
defineExpose({ say })

const blank = (runs: Run[]) => runs.every((run) => !run.look.bg && !run.look.inverse && !run.text.trim())
</script>

<template>
  <div ref="root" class="tty" tabindex="0" role="log" aria-live="off" :aria-label="words.session.screen" @keydown="key" @paste="paste" @wheel.passive="wheel">
    <span ref="probe" class="probe" aria-hidden="true">0000000000</span>
    <div v-for="(runs, row) in lines" :key="row" class="line" :class="{ blank: blank(runs) && cursor?.[0] !== row }" :data-row="row">
      <span v-for="(run, i) in runs" :key="i" v-bind="paint(run, cols)">{{ run.text }}</span>
      <i v-if="cursor?.[0] === row" class="cursor" :style="{ left: `${cursor[1]}ch` }" />
    </div>
    <p v-if="ended" role="status">{{ words.session.ended }}{{ ended.last ? `: ${ended.last}` : '' }}</p>
    <p v-if="trouble" role="alert">{{ trouble }}</p>
  </div>
</template>

<style scoped>
.tty {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 18px 10px;
  color-scheme: dark;
  font: 12.5px/19px var(--mono);
  cursor: text;
  user-select: text;
  -webkit-user-select: text;
}

.tty:focus-visible {
  outline: 1.5px solid var(--tty-agent);
  outline-offset: -1.5px;
}

.probe {
  position: absolute;
  visibility: hidden;
  white-space: pre;
}

.line {
  position: relative;
  height: 19px;
  white-space: pre;
}

/* Первая строка — поручение: полоса выше обычной и выступает за текст, как в макете. */
.line[data-row='0']:has(.bar),
.line[data-row='0'] .bar {
  height: 25px;
  line-height: 25px;
}

.line[data-row='0'] .bar {
  margin: 0 -8px;
  padding: 0 8px;
}

/* Пустая строка между ходами уже обычной, как в макете. */
.blank {
  height: 7px;
}

.line span {
  display: inline-block;
  height: 19px;
  vertical-align: top;
}

.bar {
  border-radius: 5px;
}

.sign {
  overflow: hidden;
}

.bold {
  font-weight: 700;
}

.italic {
  font-style: italic;
}

.under {
  text-decoration: underline;
}

.cursor {
  position: absolute;
  top: 2px;
  width: 1ch;
  height: 15px;
  background: var(--tty-text);
  opacity: 0.45;
}

p {
  color: var(--tty-you);
  white-space: pre-wrap;
}
</style>
