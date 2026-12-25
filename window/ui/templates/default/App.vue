<script setup lang="ts">
import { onMounted, ref } from 'vue'
import type { Core, Project } from '../../core'
import './colors.css'
import './base.css'

const { core } = defineProps<{ core: Core }>()
const projects = ref<Project[]>([])
const trouble = ref('')

onMounted(async () => {
  try {
    projects.value = await core.projects()
  } catch (e) {
    trouble.value = String(e)
  }
})
</script>

<template>
  <p v-if="trouble">{{ trouble }}</p>
  <ul v-else>
    <li v-for="p in projects" :key="p.path">{{ p.running ? '●' : '○' }} {{ p.path }}</li>
  </ul>
</template>
