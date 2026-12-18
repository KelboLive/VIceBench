import js from '@eslint/js'
import { defineConfig } from 'eslint/config'
import tseslint from 'typescript-eslint'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'

export default defineConfig(
  // Build output and dependencies are not source we author.
  { ignores: ['dist/', 'node_modules/'] },

  // Baseline JS rules, then the TypeScript rules (non-type-aware: no program
  // needed, so this runs fast and works with the TS 6 API that typescript-eslint
  // requires — see package.json's `typescript` alias note).
  js.configs.recommended,
  ...tseslint.configs.recommended,

  // React Hooks correctness (flat-config export of the v7 recommended set).
  reactHooks.configs.flat.recommended,

  // Fast Refresh: only component modules may export components. Scoped to .tsx
  // (the .ts modules are logic/tests with no components).
  {
    files: ['**/*.tsx'],
    extends: [reactRefresh.configs.vite],
  },

  // The v7 recommended set enables `set-state-in-effect`, which flags the
  // deliberate "sync local state from external/prop data" patterns used across
  // this app (draft seeding keyed on presence, closing panels when an entity
  // disappears, re-syncing a controlled input to a committed value). Each site
  // is commented in place; converting them to the render-time/key-based shapes
  // React prefers would be behavior-sensitive churn, so the rule is off here.
  {
    rules: {
      'react-hooks/set-state-in-effect': 'off',
    },
  },

  // These modules intentionally export test helpers / hooks alongside their
  // components (`densBars`, `buildLabel`, `settingsDiffer`, `groupOf`,
  // `callTone`, `tileRender`, `useStore`). Splitting them into separate modules
  // is unnecessary churn, so Fast Refresh's export rule is relaxed for them.
  {
    files: [
      'src/hud.tsx',
      'src/state.tsx',
      'src/tabs/AbTest.tsx',
      'src/tabs/GameSettings.tsx',
      'src/tabs/History.tsx',
      'src/tabs/Scenes.tsx',
    ],
    rules: {
      'react-refresh/only-export-components': 'off',
    },
  },
)