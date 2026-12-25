<script setup lang="ts">
import { computed } from 'vue'
import type { Step, View } from '../../core'
import type { Words } from '../../words'
import Icon from './Icon.vue'
import PathCell from './PathCell.vue'
import { stepName, walk } from './walk'

/** Путь задачи по веткам: чего нет в настройках, того нет в шагах, и блока ветки тоже. */
const { view, words, selected } = defineProps<{ view: View; words: Words; selected: string }>()

const path = computed(() => walk(view, selected))
const groups = computed(() => {
  if (!path.value) return []
  const { steps, at } = path.value
  // Без общей ветки задача вливается сразу в основную.
  const shared = steps.some((s) => s.name === 'run')
  const { epic, base, live } = view.road
  const kinds = {
    task: { icon: 'branch', label: words.branches.task },
    epic: { icon: 'epic', label: epic ? words.branches.epic : words.branches.shared },
    base: { icon: 'branch', label: base },
    release: { icon: 'release', label: words.branches.release },
    live: { icon: 'store', label: live },
  } as const
  const kind = (name: Step['name']) => {
    if (name === 'code' || name === 'check' || name === 'accept') return 'task'
    if (name === 'merge') return shared ? 'epic' : 'base'
    return name === 'review' || name === 'run' ? 'epic' : name
  }
  const out: { key: keyof typeof kinds; icon: (typeof kinds)[keyof typeof kinds]['icon']; label: string | null; here: boolean; cells: { step: Step; i: number }[] }[] = []
  steps.forEach((step, i) => {
    const key = kind(step.name)
    if (out.at(-1)?.key !== key) out.push({ key, ...kinds[key], here: false, cells: [] })
    out.at(-1)!.cells.push({ step, i })
    if (i === at) out.at(-1)!.here = true
  })
  return out
})

const stops = (name: Step['name']) => view.road.stops.includes(name)
const spoken = (step: Step) => [stepName(words, view, step.name), words.stepState[step.state], stops(step.name) ? words.stopBefore : ''].filter(Boolean).join(', ')
</script>

<template>
  <div v-if="path" class="path">
    <div class="groups" role="list" :aria-label="words.path">
      <div v-for="g in groups" :key="g.key" class="group" :class="[`of-${g.cells.length}`, { here: g.here }]">
        <span class="branch"><Icon :name="g.icon" /><span>{{ g.label }}</span></span>
        <div class="cells">
          <PathCell
            v-for="{ step, i } in g.cells"
            :key="step.name"
            :step="step"
            :name="stepName(words, view, step.name)"
            :short="stepName(words, view, step.name, true)"
            :spoken="spoken(step)"
            :tone="i === path.at ? path.tone : step.state === 'done' ? 'done' : ''"
            :current="i === path.at"
            :stopped="stops(step.name)"
            :first="i === 0"
            :last="i === path.steps.length - 1"
          />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.path {
  flex: none;
  margin: 8px 14px 0;
  container-type: inline-size;
}

.groups {
  display: flex;
  gap: 3px;
}

/* Ширина блока — по числу его шагов. */
.group {
  flex: 1 1 32px;
  min-width: 0;
  height: 73px;
  padding-top: 4px;
  border-radius: 4px;
  background: var(--panel);
  color: var(--text-dim);
}

.of-2 { flex-grow: 2; }
.of-3 { flex-grow: 3; }
.of-4 { flex-grow: 4; }

.group.here {
  border-radius: 12px;
  background: var(--panel-strong);
  color: var(--text);
}

.branch {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 18px;
  padding: 0 4px 0 11px;
  font-size: var(--small);
  line-height: 15px;
}

.branch span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.here .branch {
  font-weight: 500;
}

.branch svg {
  width: 12px;
  height: 12px;
}

.cells {
  display: flex;
}

.cells {
  display: flex;
}

@container (max-width: 760px) {
  .branch {
    padding-left: 6px;
  }
}

/* Совсем узко: у ветки из одного шага остаётся значок. */
@container (max-width: 500px) {
  .of-1 .branch span {
    display: none;
  }
}
</style>
