/**
 * Reports a failed command to the backend's error log.
 *
 * Command-level `Err` returns reject the invoke and do NOT arrive as telemetry
 * toasts (only `notify()` messages do), so without this report a failed command
 * would leave no durable trace — just a toast that fades after a few seconds.
 * The generated API wrapper (`api.generated.ts`, emitted by tools/gen-api.mjs)
 * calls this on every rejected invoke, fire-and-forget, before re-throwing so
 * the caller's own error handling (the toast) is untouched.
 *
 * Fire-and-forget on purpose: reporting must never block or break the caller's
 * error path. In demo mode this command IS mirrored (`src/demo/ipc.ts`
 * resolves `null` — the command's unit return), so the invoke resolves and
 * the catch only fires on real-backend failures.
 */
import { invoke } from '@tauri-apps/api/core';

export function reportCommandError(command: string, err: unknown): void {
  const message = err instanceof Error ? err.message : String(err);
  invoke('report_frontend_error', { command, message }).catch(() => {});
}