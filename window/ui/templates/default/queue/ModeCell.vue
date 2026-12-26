<script setup lang="ts">
import { computed } from 'vue'
import type { Row } from '../../../core'
import type { Words } from '../../../words'
import Icon from '../Icon.vue'
import { ICONS } from '../inspector/modes'

/** Пойдёт задача сама или где-то остановится; у сделанной и у вашей клетка пустая. */
const props = defineProps<{ row: Row; words: Words }>()
/** Эпик вливают вы и рискованное читаете: такая «сама» задача всё равно встанет. */
const shown = computed(() => (props.row.mode === 'auto' && props.row.stops.length ? 'stop' : props.row.mode))
</script>

<template>
  <div class="mode">
    <template v-if="row.step !== 4 && row.mark !== 'own'">
      <Icon :name="ICONS[shown]" />
      <span>{{ words.modes[shown] }}</span>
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
