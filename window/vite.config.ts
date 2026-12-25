import vue from '@vitejs/plugin-vue'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  root: 'ui',
  plugins: [vue()],
  build: { outDir: '../dist', emptyOutDir: true, target: ['safari17.5', 'chrome123'] },
  test: { environment: 'jsdom' },
})
