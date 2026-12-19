/**
 * gen-api wording guard — the drift tool's coverage-gap info line must
 * describe what demo mode actually does with unmirrored commands: the
 * `default:` case in demo/ipc.ts *throws* (a rejected promise the frontend
 * surfaces as an error toast), not a silent no-op. Pinned here so the
 * wording can't drift back to "inert default" (Area 4 Low finding).
 *
 * Every command currently has an explicit demo case (the five real-backend
 * commands the demo can't simulate are inert passthroughs, not throws), so
 * the info line is absent today. The positive assertion is therefore
 * conditional: if a future command lands without a demo case and the line
 * reappears, it must describe the rejection — never an inert no-op.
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
    const infoLine = out
      .split('\n')
      .find((line) => line.includes('commands have no demo IPC case'));
    if (infoLine !== undefined) {
      expect(infoLine).toContain('reject in demo mode');
    }
  });
});