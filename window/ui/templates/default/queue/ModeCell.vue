<script setup lang="ts">
import type { Row } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'

/** Пойдёт задача сама или где-то остановится; у сделанной и у вашей клетка пустая. */
defineProps<{ row: Row; words: Words }>()
</script>

<template>
  <div class="mode">
    <template v-if="row.step !== 4 && row.mark !== 'own'">
      <Icon :name="row.stops.length ? 'stop' : 'auto'" />
      <span>{{ row.stops.length ? words.list.stop : words.list.auto }}</span>
    </template>
  </div>
</template>

<style scoped>
.mode {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  padding: 0 4px 0 9px;
  border-radius: 4px;
  background: var(--panel);
  color: var(--text-dim);
  font-size: 12px;
}

/* Выбранную строку отмечает сама строка, здесь только цвет. */
[aria-selected='true'] .mode {
  background: var(--panel-strong);
}

.mode span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.mode svg {
  flex: none;
  width: 13px;
  height: 13px;
}

@container (max-width: 760px) {
  .mode {
    justify-content: center;
    padding: 0;
  }

  /* Слово остаётся для VoiceOver. */
  .mode span {
    width: 0;
  }
}
</style>
