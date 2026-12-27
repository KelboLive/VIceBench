import type { MessageKind } from './api';

/** Noticing it and looking over, then about 15 letters a second. */
const reading = (text: string) => 2000 + text.length * 65;

/** At least and at most, in milliseconds. A warning can come while someone is
 * in the game, and an error has to be read, understood and maybe photographed. */
const LIMITS: Record<MessageKind, [number, number]> = {
  Info: [3500, 9000],
  Warn: [8000, 16000],
  Error: [15000, 30000],
};
/** With something to press on it. */
const TO_PRESS = 8000;

/** How long a message stays up by itself. It waits while the pointer is on it. */
export function toastTime(text: string, kind: MessageKind, pressable = false): number {
  const [least, most] = LIMITS[kind];
  return Math.min(most, Math.max(reading(text), least, pressable ? TO_PRESS : 0));
}
/** What's left once the pointer moves off it. */
export const TOAST_AFTER_HOVER = 3000;
