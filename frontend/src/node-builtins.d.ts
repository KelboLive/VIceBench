/**
 * Minimal ambient declarations for the three node builtins that
 * gen-api-wording.test.ts uses to spawn `node tools/gen-api.mjs --check`.
 *
 * tsconfig.app.json pins `types` to ["vite/client"], so @types/node is not in
 * the app program (see the matching note in demo-parity.test.ts:27-29). Rather
 * than pull @types/node in — which would leak node globals (`process`,
 * `Buffer`, …) into every browser file — we declare only the modules this one
 * test imports, scoped to what it actually calls. Vitest runs the test in a
 * node environment, so the real modules resolve at runtime; these types just
 * satisfy `tsc -b`. If another test ever needs a node builtin, add it here
 * rather than widening the program's types.
 */

declare module 'node:child_process' {
  export function execFileSync(
    command: string,
    args?: readonly string[],
    options?: { cwd?: string; encoding?: string },
  ): string;
}

declare module 'node:path' {
  const path: {
    resolve(...paths: string[]): string;
    dirname(path: string): string;
  };
  export default path;
}

declare module 'node:url' {
  export function fileURLToPath(url: string | URL): string;
}