/**
 * gen-api wording guard — the drift tool's coverage-gap info line must
 * describe what demo mode actually does with unmirrored commands: the
 * `default:` case in demo/ipc.ts *throws* (a rejected promise the frontend
 * surfaces as an error toast), not a silent no-op. Pinned here so the
 * wording can't drift back to "inert default" (Area 4 Low finding).
 */
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

describe('gen-api coverage-gap wording', () => {
  it('describes unmirrored commands as rejecting in demo mode, not inert', () => {
    const out = execFileSync('node', ['tools/gen-api.mjs', '--check'], {
      cwd: repoRoot,
      encoding: 'utf8',
    });
    expect(out).not.toContain('inert default');
    expect(out).toContain('reject in demo mode');
  });
});