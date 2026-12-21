/**
 * The "Copied" feedback every copy button shares (History's Copy Summary,
 * AbTest's Copy Summary, GameSettings' Copy ini).
 *
 * Each tab used to carry a verbatim copy of the same subtle logic: the
 * clipboard-availability check, the success-only `copied` flag, the 1.5 s
 * reset timer, and the one-timer-at-a-time re-arm (a second click re-arms
 * the full window instead of letting the first timer reset `copied`
 * mid-feedback) plus the unmount clear. The logic now lives here once.
 *
 * `copy` resolves `true` when the text landed on the clipboard, `false` when
 * the API is unavailable or the write failed — callers can branch on it if
 * they ever need to. The toast wording stays identical to the original so
 * the user-visible behavior is unchanged.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { useStore } from '../state';

export interface CopiedFeedback {
  /** True for 1.5 s after a successful copy — drives the "Copied" label. */
  copied: boolean;
  /** Copy `text`; shows the brief "Copied" feedback on success only. */
  copy: (text: string) => Promise<boolean>;
}

export function useCopiedFeedback(): CopiedFeedback {
  const { pushToast } = useStore();
  const [copied, setCopied] = useState(false);
  /** Pending "Copied" reset timer — tracked so repeat clicks don't stack
   *  timers (which would reset `copied` early) and unmount clears it. */
  const copiedTimer = useRef<number | null>(null);

  // Clear the pending reset on unmount so the timer can't fire against a
  // torn-down component.
  useEffect(() => {
    return () => {
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    };
  }, []);

  const copy = useCallback(
    async (text: string): Promise<boolean> => {
      if (!navigator.clipboard) {
        // Clipboard API unavailable (e.g. insecure context) — surface it instead
        // of a silently dead button.
        pushToast('Clipboard unavailable in this context.', 'Error');
        return false;
      }
      // Only show "Copied" on success — don't lie to the user if the clipboard
      // write fails (e.g. permission denied, insecure context).
      try {
        await navigator.clipboard.writeText(text);
      } catch (err) {
        // Clipboard write failed — surface it instead of failing silently.
        console.error('clipboard copy failed', err);
        pushToast("Couldn't copy to the clipboard.", 'Error');
        return false;
      }
      setCopied(true);
      // One timer at a time: a second click re-arms the full 1.5 s instead of
      // letting the first timer reset `copied` mid-feedback.
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
      copiedTimer.current = window.setTimeout(() => {
        setCopied(false);
        copiedTimer.current = null;
      }, 1500);
      return true;
    },
    [pushToast],
  );

  return { copied, copy };
}