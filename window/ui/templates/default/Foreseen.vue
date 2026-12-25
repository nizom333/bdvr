<script setup lang="ts">
import { provideNow } from './now'

/** Всё внутри считает время от `at`, а без него — от настоящего. */
const { at } = defineProps<{ at: number | null }>()
provideNow(() => at)
</script>

<template><slot /></template>
