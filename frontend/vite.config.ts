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
  // Unit tests. The verdict parity suite in src/lib/verdict.test.ts asserts
  // the same shared vectors the Rust side asserts in src-tauri/src/ab_test.rs.
  // The global environment stays `node` (pure-logic tests); component tests
  // opt into jsdom per file via a `@vitest-environment jsdom` docblock.
  test: {
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx'],
    setupFiles: ['./src/test-setup.ts'],
  },
})
