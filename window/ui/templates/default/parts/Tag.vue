<script setup lang="ts">
defineProps<{ tone?: 'plain' | 'you' | 'agent' | 'program' }>()
</script>

<template>
  <span :class="tone ?? 'plain'"><slot /></span>
</template>

<style scoped>
span {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 5px;
  padding: 3px 7px;
  border-radius: 7px;
  font-size: var(--small);
  font-weight: 500;
  line-height: 15px;
}

.plain {
  background: var(--raised);
  box-shadow: var(--shadow-small);
}

.you {
  background: var(--you);
  color: var(--you-on);
}

.agent {
  background: var(--agent);
  color: var(--agent-on);
}

.program {
  background: var(--program);
  color: var(--program-on);
}
</style>
