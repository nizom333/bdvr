<script setup lang="ts">
import { computed } from 'vue'
import type { Words } from '../../../words'
import Icon, { type IconName } from '../Icon.vue'
import Switch from '../parts/Switch.vue'
import type { Model } from './draft'

/** Журнал, снимок и срочность. У задачи — только то, что к ней приложили. */
const { d, words } = defineProps<{ d: Model; words: Words }>()

const file = (path: string) => path.split(/[\\/]/).pop()!

interface Row {
  key: string
  icon: IconName
  title: string
  sub: string
  on: boolean
  set: (on: boolean) => unknown
}

const rows = computed(() => {
  const bug = d.kind === 'bug'
  const out: Row[] = []
  const found = d.form.log
  if (d.fields.dropped) out.push({ key: 'dropped', icon: 'file', title: words.create.logFile, sub: file(d.fields.dropped), on: true, set: () => (d.fields.dropped = null) })
  else if (bug && found) {
    const at = new Date(found.at).toLocaleString(words.locale, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
    out.push({ key: 'log', icon: 'file', title: words.create.lastError(found.name), sub: `${found.error} · ${at}`, on: d.withLog, set: (on) => (d.withLog = on) })
  }
  if (bug || d.fields.shot) {
    const shot = d.fields.shot
    out.push({ key: 'shot', icon: 'image', title: words.create.shot, sub: shot ? file(shot) : words.create.shotHint, on: !!shot, set: (on) => (on ? d.picture() : (d.fields.shot = null)) })
  }
  if (bug) out.push({ key: 'urgent', icon: 'hot', title: words.create.urgent, sub: words.create.urgentHint, on: d.fields.urgent, set: (on) => (d.fields.urgent = on) })
  return out
})
</script>

<template>
  <ul v-if="rows.length">
    <li v-for="row in rows" :key="row.key">
      <span class="tile"><Icon :name="row.icon" /></span>
      <span class="text">
        <strong>{{ row.title }}</strong>
        <small>{{ row.sub }}</small>
      </span>
      <Switch :on="row.on" :label="row.title" @change="row.set" />
    </li>
  </ul>
</template>

<style scoped>
ul {
  max-width: 520px;
  margin: 0;
  padding: 0;
  list-style: none;
}

li {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 46px;
  padding: 6px 0;
}

li + li {
  border-top: 1px solid var(--line);
}

.tile {
  display: grid;
  flex: none;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: 7px;
  background: var(--panel-strong);
}

.tile svg {
  width: 14px;
  height: 14px;
}

.text {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

strong {
  font-weight: 500;
}

small {
  overflow: hidden;
  color: var(--text-dim);
  font-size: var(--small);
  white-space: nowrap;
  text-overflow: ellipsis;
}
</style>
