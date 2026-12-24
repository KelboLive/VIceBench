import path from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  // The map picture is shared with the in-game menu (src-tauri/hud-assets).
  server: { fs: { allow: ['..'] } },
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
    // Floors set at-or-slightly-below the actual baseline (measured via
    // `npm run test:coverage`: statements ~74.1-74.7%, branches
    // ~66.5-67.1%, functions ~67.6-67.9%, lines ~75.6-76.3% (the suite has a
    // little run-to-run variance), so today's suite passes but a
    // future PR can't silently drop coverage. Raise these as coverage improves
    // — never lower them to make a failing PR pass.
    coverage: {
      thresholds: {
        statements: 74,
        branches: 66,
        functions: 67,
        lines: 75,
      },
    },
  },
})
