<script setup lang="ts">
import { computed } from 'vue'
import { moment, type Keep, type Level, type View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { useNow } from '../now'
import Button from '../parts/Button.vue'
import Choice from '../parts/Choice.vue'
import type { Model } from './draft'
import Modes from './Modes.vue'
import Road from './Road.vue'

/** Правая панель: режим, эпик, куда пойдёт и когда — и три кнопки записи. */
const { d, view, words } = defineProps<{ d: Model; view: View; words: Words }>()
defineEmits<{ write: [keep: Keep] }>()

const now = useNow()
const epics = computed(() => [{ value: '', label: words.create.noEpic }, ...d.form.epics.map((e) => ({ value: e.id, label: e.title }))])
const levels = computed(() => [{ value: '', label: words.create.rated }, ...(['simple', 'medium', 'hard'] as const).map((l) => ({ value: l, label: words.create.levels[l] }))])

/** Прогноза нет — строк нет. */
const times = computed(() => {
  if (!d.check.soon || d.kind === 'big') return null
  const [from, to] = d.check.soon.map((m) => moment(m, now.value))
  const clock = (at: number) => new Date(at).toLocaleTimeString(words.locale, { hour: '2-digit', minute: '2-digit' })
  return { from: from! - now.value < 60000 ? words.create.soonNow : clock(from!), to: words.create.around(clock(to!)) }
})
const missing = computed(() => {
  if (d.ready || d.kind === 'bug') return ''
  if (d.kind === 'big') return d.parts.length ? '' : words.create.noParts
  return d.fields.criteria.some((c) => c.trim()) ? '' : words.create.noCriteria
})
</script>

<template>
  <aside :aria-label="words.mode">
    <Modes :stop="d.fields.stop" :words="words" @pick="(stop) => (d.fields.stop = stop)" />
    <p v-if="d.kind !== 'big'" class="line">
      <strong>{{ words.create.epic }}</strong>
      <Choice :value="d.fields.epic ?? ''" :options="epics" :label="words.create.epic" @pick="(v) => (d.fields.epic = v || null)" />
    </p>
    <Road :view="view" :words="words" :stop="d.fields.stop" />
    <div class="facts">
      <template v-if="times">
        <p class="line"><span>{{ words.create.starts }}</span><b>{{ times.from }}</b></p>
        <p class="line"><span>{{ words.create.done }}</span><b>{{ times.to }}</b></p>
      </template>
      <template v-if="d.kind !== 'big'">
        <p class="line">
          <span>{{ words.create.complexity }}</span>
          <Choice :value="d.fields.complexity ?? ''" :options="levels" :label="words.create.complexity" @pick="(v) => (d.fields.complexity = (v || null) as Level | null)" />
        </p>
        <p class="line"><span>{{ words.create.model }}</span><span>{{ words.create.byLevel }}</span></p>
      </template>
    </div>
    <p v-if="missing" class="missing">{{ missing }}</p>
    <Button class="main" kind="black" :disabled="!d.ready || !!d.busy" @click="$emit('write', 'queue')">
      <Icon :name="d.kind === 'bug' && d.fields.urgent ? 'hot' : 'queue'" />{{ words.create.queue }}
    </Button>
    <div class="other">
      <Button :disabled="!d.ready || !!d.busy" @click="$emit('write', 'aside')"><Icon name="done" />{{ words.create.aside }}</Button>
      <Button :disabled="!d.fields.title.trim() || (d.kind === 'big' && !d.parts.length) || !!d.busy" @click="$emit('write', 'later')"><Icon name="later" />{{ words.create.later }}</Button>
    </div>
  </aside>
</template>

<style scoped>
aside {
  display: flex;
  flex: none;
  flex-direction: column;
  width: 328px;
  padding: 16px;
  border-radius: 13px;
  background: var(--panel);
}

strong {
  font-weight: 600;
}

svg {
  width: 14px;
  height: 14px;
}

.line {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  min-height: 28px;
}

p.line:has(strong) {
  margin-top: 10px;
}

.facts {
  margin-top: 10px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

.missing {
  margin-top: 10px;
  color: var(--you-text);
  font-weight: 500;
  line-height: 18px;
}

.main {
  min-height: 32px;
  margin-top: 16px;
  border-radius: 9px;
}

.other {
  display: flex;
  gap: 6px;
  margin-top: 6px;
}

.other > * {
  flex: 1 0 auto;
  min-height: 32px;
  white-space: nowrap;
}
</style>
