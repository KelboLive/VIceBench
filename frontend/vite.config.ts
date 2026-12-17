import path from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    rollupOptions: {
      input: {
        main: path.resolve(import.meta.dirname, 'index.html'),
        hud: path.resolve(import.meta.dirname, 'hud.html'),
      },
    },
  },
  // Unit tests (pure logic only — no DOM). The verdict parity suite in
  // src/lib/verdict.test.ts asserts the same shared vectors the Rust side
  // asserts in src-tauri/src/ab_test.rs.
  test: {
    include: ['src/**/*.test.ts'],
  },
})
