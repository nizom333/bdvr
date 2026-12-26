<script setup lang="ts">
/** Черта показанного момента: `left` — доля шкалы в процентах. */
defineProps<{ left: number; label: string; hint: string; foreseen: boolean }>()
</script>

<template>
  <div class="over">
    <div class="slide" :style="{ transform: `translateX(${left}%)` }">
      <i class="line" :class="{ foreseen }">
        <b v-if="label" :class="{ end: left > 80 }">
          <span>{{ label }}</span>
          <em v-if="hint && left <= 80">{{ hint }}</em>
        </b>
      </i>
    </div>
  </div>
</template>

<style scoped>
.over {
  position: absolute;
  inset: -4px 0 -27px 78px;
  pointer-events: none;
}

.slide {
  height: 100%;
}

.line {
  position: absolute;
  top: 0;
  bottom: 0;
  left: -1px;
  width: 2px;
  background: var(--program);
}

.line.foreseen {
  background: repeating-linear-gradient(180deg, var(--program) 0 4px, transparent 4px 7px);
}

b {
  position: absolute;
  bottom: 100%;
  left: 0;
  display: flex;
  align-items: center;
  gap: 7px;
  margin-bottom: 1px;
  font-size: 11px;
  font-style: normal;
  line-height: 16px;
  white-space: nowrap;
}

b.end {
  right: 0;
  left: auto;
}

b span {
  padding: 0 5px;
  border-radius: 4px 4px 4px 0;
  background: var(--program);
  color: var(--program-on);
}

em {
  color: var(--text-dim);
  font-style: normal;
  font-weight: 400;
}
</style>
