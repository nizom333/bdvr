<script setup lang="ts">
import { computed } from 'vue'
import type { Fix, View } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import Edge from '../inspector/Edge.vue'
import FixCard from './FixCard.vue'
import { keyOf, type Fixing } from './fixes'

const { view, words, fixing } = defineProps<{ view: View; words: Words; fixing: Fixing }>()
const width = defineModel<number>('width', { required: true })
defineEmits<{ hide: [] }>()
const { found, proposed, busy, trouble } = fixing

const titles = computed(() => new Map(view.sections.flatMap((s) => s.rows).map((r) => [r.id, r.title])))
const title = (id: string) => titles.value.get(id) ?? id
const name = (path: string) => path.split('/').pop()!

const cards = computed(() =>
  (found.value ?? []).map((fix: Fix) => {
    const key = keyOf(fix)
    const say = words.fixes
    if (fix.fix === 'merge') return { key, fix, icon: 'merge' as const, title: say.together(title(fix.keep), title(fix.other)), text: say.togetherWhy(name(fix.path)), action: say.merge }
    if (fix.fix === 'path') return { key, fix, icon: 'blocked' as const, title: say.lost(title(fix.id)), text: fix.to ? say.moved(name(fix.from), fix.to) : say.gone(fix.from), action: say.repair }
    const offered = proposed.value.get(fix.id)
    const text = offered ? '' : busy.value === key || busy.value === 'all' ? say.proposing : say.willPropose
    return { key, fix, icon: 'accept' as const, title: say.noCriteria(title(fix.id)), text, action: say.take, offered }
  }),
)
</script>

<template>
  <aside class="fixes" :aria-label="words.fixes.title">
    <Edge v-model="width" :label="words.resize" />
    <header>
      <button type="button" class="hide" :aria-label="words.hide" @click="$emit('hide')"><Icon name="inspector" /></button>
      <h2>{{ words.fixes.title }}</h2>
    </header>
    <p v-if="!found || !cards.length" class="none">{{ found ? words.fixes.none : words.fixes.checking }}</p>
    <ul>
      <FixCard v-for="card in cards" :key="card.key" :icon="card.icon" :title="card.title" :text="card.text" :action="card.action" :busy="!!busy" @act="fixing.fix(card.fix)">
        <template v-if="'offered' in card && card.offered && card.fix.fix === 'criteria'" #default>
          <ul class="offered">
            <li v-for="(line, i) in card.offered" :key="i">{{ line }}</li>
          </ul>
          <div class="pair">
            <button type="button" :disabled="!!busy" @click="fixing.save(card.fix.id)">{{ words.fixes.save }}</button>
            <button type="button" :disabled="!!busy" @click="fixing.drop(card.fix.id)">{{ words.fixes.drop }}</button>
          </div>
        </template>
      </FixCard>
    </ul>
    <p v-if="trouble" class="trouble" role="alert">{{ trouble }}</p>
    <button v-if="cards.length" type="button" class="all" :disabled="!!busy" @click="fixing.all()">{{ words.fixes.all }}</button>
    <p class="hint">{{ words.board.hint }}</p>
  </aside>
</template>

<style scoped src="../inspector/panel.css"></style>
<!-- Без scoped: с двумя вынесенными scoped-файлами vitest не всегда собирает компонент; правила и так под `aside.fixes`. -->
<style src="./fixes.css"></style>
