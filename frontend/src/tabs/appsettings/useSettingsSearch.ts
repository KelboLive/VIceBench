/**
 * Finding a setting by its words. The rows are spread over many cards, so this
 * looks at what's on the page rather than keeping a second list of it that has to
 * be kept in step: what doesn't match is marked, and the stylesheet hides it.
 */
import { useLayoutEffect, type RefObject } from 'react';

const words = (e: Element): string => (e.textContent ?? '').toLowerCase();

/** Marks what doesn't match in `page`. Returns whether anything does. */
function mark(page: HTMLElement, query: string): boolean {
  let any = false;
  page.querySelectorAll<HTMLElement>('.as-page > *').forEach(card => {
    // All of a card whose name or explanation matches, or else its matching rows.
    const about = [...card.querySelectorAll('h3, p')].filter(e => e.closest('.kv') === null);
    const whole = about.some(e => words(e).includes(query));
    let found = whole;
    card.querySelectorAll<HTMLElement>('.kv').forEach(row => {
      const hit = whole || words(row).includes(query);
      row.toggleAttribute('data-miss', !hit);
      found ||= hit;
    });
    card.toggleAttribute('data-miss', !found);
    any ||= found;
  });
  return any;
}

export function useSettingsSearch(page: RefObject<HTMLElement | null>, query: string): void {
  const wanted = query.trim().toLowerCase();
  // After every render: the rows change while they're being searched.
  useLayoutEffect(() => {
    const el = page.current;
    if (el === null) return;
    if (wanted === '') el.querySelectorAll('[data-miss]').forEach(e => e.removeAttribute('data-miss'));
    el.toggleAttribute('data-nothing', wanted !== '' && !mark(el, wanted));
  });
}
