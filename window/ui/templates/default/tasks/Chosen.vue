<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Demand, Row, Target } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Edge from '../inspector/Edge.vue'
import { ICONS } from '../inspector/modes'
import { useTell } from '../inspector/tell'
import './chosen.css'

/** Что сделать с выбранными разом. `bar` — полосой снизу, когда колонки справа нет. */
const props = defineProps<{ rows: Row[]; words: Words; bar: boolean; tell: (what: Demand) => Promise<void> }>()
const width = defineModel<number>('width', { required: true })
const emit = defineEmits<{ done: []; start: [target: Target] }>()

const issues = computed(() => props.rows.map((r) => r.id))
/** Общий режим; разный — не отмечен никакой. */
const own = (r: Row) => (r.own ? r.mode : 'rule')
const mode = computed(() => (props.rows.every((r) => own(r) === own(props.rows[0]!)) ? own(props.rows[0]!) : ''))
const naming = ref<'group' | 'start' | false>(false)
const name = ref('')
const { busy, trouble, tell: run } = useTell(props.words)

const act = (what: Demand) => run(() => props.tell(what))
/** После этих поручений набор уже не тот, что выбирали. */
const spend = async (what: Demand) => (await act(what)) && emit('done')

// Начать выбранное — это собрать их в группу и открыть её экран.
async function group() {
  const called = name.value.trim()
  const start = naming.value === 'start'
  if (!called || !(await act({ do: 'group', issues: issues.value, name: called }))) return
  naming.value = false
  if (start) emit('start', { group: called })
  emit('done')
}
</script>

<template>
  <aside class="card chosen" :class="{ bar }" :aria-label="words.table.chosen">
    <Edge v-if="!bar" v-model="width" :label="words.resize" />
    <header>
      <p class="dim">{{ words.table.chosen }}</p>
      <h2>{{ words.table.count(rows.length) }}</h2>
      <p class="dim numbers">{{ rows.map((r) => r.number).join(', ') }}</p>
    </header>
    <section class="modes" role="radiogroup" :aria-label="words.table.modeAll">
      <h3>{{ words.table.modeAll }}</h3>
      <button v-for="m in ['rule', 'auto', 'stop', 'step', 'mine'] as const" :key="m" type="button" role="radio" :aria-checked="mode === m" :disabled="busy" @click="act({ do: 'mode', issues, mode: m })">
        <Icon :name="m === 'rule' ? 'rule' : ICONS[m]" />
        <span>{{ words.modes[m] }}</span>
        <svg class="way" width="84" height="11" viewBox="0 0 84 11" aria-hidden="true">
          <path d="M0 5.5H84" />
          <rect v-if="m === 'stop' || m === 'step'" x="62" y="0" width="2" height="11" rx="1" />
          <rect v-if="m === 'step'" x="10" y="0" width="2" height="11" rx="1" />
        </svg>
      </button>
    </section>
    <section class="acts">
      <button type="button" class="first" :disabled="busy" @click="spend({ do: 'first', issues })"><Icon name="front" />{{ words.table.first }}</button>
      <div class="rest">
        <button type="button" :disabled="busy" :aria-expanded="naming === 'group'" @click="naming = naming === 'group' ? false : 'group'">{{ words.table.group }}</button>
        <button type="button" :disabled="busy" :aria-expanded="naming === 'start'" @click="naming = naming === 'start' ? false : 'start'">{{ words.start.chosen }}</button>
        <button type="button" :disabled="busy" @click="spend({ do: 'merge', issues })">{{ words.table.merge }}</button>
        <button type="button" :disabled="busy" @click="spend({ do: 'defer', issues })">{{ words.table.defer }}</button>
      </div>
      <form v-if="naming" class="name" @submit.prevent="group">
        <input v-model="name" type="text" :aria-label="words.table.groupName" :placeholder="words.table.groupName" autofocus @keydown.esc.stop="naming = false" />
        <button type="submit" :disabled="busy || !name.trim()">{{ words.table.add }}</button>
      </form>
      <p v-if="trouble" class="trouble" role="alert">{{ trouble }}</p>
    </section>
  </aside>
</template>

<style scoped src="../inspector/panel.css"></style>
