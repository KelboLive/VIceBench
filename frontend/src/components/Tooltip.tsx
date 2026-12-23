import {
  cloneElement,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type MouseEvent,
  type ReactElement,
  type ReactNode,
} from 'react';

/** Delay before showing, so a passing cursor doesn't flicker the bubble. */
const SHOW_DELAY_MS = 320;
/** Clearance kept between the bubble and the viewport edge, and between the
 *  bubble and its anchor. */
const VIEWPORT_MARGIN = 8;
const ANCHOR_GAP = 8;

/** True once, and live for the component's lifetime — reduced-motion is a
 *  stable device setting, not something that flips mid-hover. */
function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

/**
 * Themed replacement for the native `title=` tooltip: a floating card shown
 * above the wrapped anchor on hover or focus, positioned above it and
 * centered, then clamped so it never runs past the viewport edge — the #1
 * complaint about the browser's own tooltip.
 *
 * Positions with `position: fixed` and raw viewport math (measured off the
 * anchor's own `getBoundingClientRect`) rather than a `position: relative`
 * wrapper, so dropping this in doesn't change the anchor's box and doesn't
 * disturb a parent's flex/grid sizing of its direct children (e.g.
 * `.statgrid > *`, `.row` gaps) — callers wrap the anchor in place with no
 * other layout changes.
 *
 * Takes exactly one child (the anchor) and clones it to attach the
 * hover/focus handlers and `aria-describedby`, merging with whatever the
 * anchor already sets for those. The anchor's DOM node is read off each
 * event's own `currentTarget` rather than a ref, so no ref needs to be
 * merged with one the anchor might already carry.
 */
export function Tooltip({
  content,
  children,
}: {
  content: ReactNode;
  children: ReactElement;
}): ReactElement {
  const [mounted, setMounted] = useState(false);
  const [shown, setShown] = useState(false);
  const [pos, setPos] = useState<{ top: number; left: number } | null>(null);
  const anchorRef = useRef<HTMLElement | null>(null);
  const bubbleRef = useRef<HTMLDivElement | null>(null);
  const showTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const tooltipId = useId();

  const clearShowTimer = () => {
    if (showTimer.current !== null) {
      clearTimeout(showTimer.current);
      showTimer.current = null;
    }
  };

  const open = (anchor: HTMLElement) => {
    anchorRef.current = anchor;
    clearShowTimer();
    if (prefersReducedMotion()) {
      setMounted(true);
      setShown(true);
      return;
    }
    showTimer.current = setTimeout(() => setMounted(true), SHOW_DELAY_MS);
  };

  const close = () => {
    clearShowTimer();
    setShown(false);
    if (prefersReducedMotion()) setMounted(false);
  };

  // Mounting (opacity 0, no `.show`) and enabling the `.show` class are two
  // separate steps — flipping both in the same tick would start the bubble
  // already at its end state and skip the CSS transition entirely. A frame
  // between them gives the browser something to transition from.
  useEffect(() => {
    if (!mounted || prefersReducedMotion()) return;
    const raf = requestAnimationFrame(() => setShown(true));
    return () => cancelAnimationFrame(raf);
  }, [mounted]);

  // Once shown flips back off, let the fade-out finish before unmounting —
  // dropping the node immediately on mouseleave would cut the transition
  // short. Reduced motion skips this: `close()` above unmounts at once.
  useEffect(() => {
    if (shown || !mounted || prefersReducedMotion()) return;
    const t = setTimeout(() => setMounted(false), 140);
    return () => clearTimeout(t);
  }, [shown, mounted]);

  // Position above the anchor, centered, then clamp horizontally (and flip
  // to below, if there isn't room above) so the bubble never overflows the
  // viewport edge.
  useLayoutEffect(() => {
    if (!mounted) return;
    const anchor = anchorRef.current;
    const bubble = bubbleRef.current;
    if (anchor === null || bubble === null) return;
    const a = anchor.getBoundingClientRect();
    const b = bubble.getBoundingClientRect();
    let top = a.top - b.height - ANCHOR_GAP;
    if (top < VIEWPORT_MARGIN) top = a.bottom + ANCHOR_GAP;
    let left = a.left + a.width / 2 - b.width / 2;
    const maxLeft = window.innerWidth - b.width - VIEWPORT_MARGIN;
    left = Math.min(Math.max(left, VIEWPORT_MARGIN), Math.max(maxLeft, VIEWPORT_MARGIN));
    setPos({ top, left });
  }, [mounted, content]);

  useEffect(() => clearShowTimer, []);

  // No ref is attached to the anchor: the anchor's node comes straight off
  // each event's own `currentTarget` instead, so cloning never has to merge
  // (or read) a ref the anchor might already carry.
  const childProps = children.props as Record<string, unknown>;
  const anchor = cloneElement(children as ReactElement<Record<string, unknown>>, {
    onMouseEnter: (e: MouseEvent<HTMLElement>) => {
      (childProps.onMouseEnter as ((e: MouseEvent) => void) | undefined)?.(e);
      open(e.currentTarget);
    },
    onMouseLeave: (e: MouseEvent) => {
      (childProps.onMouseLeave as ((e: MouseEvent) => void) | undefined)?.(e);
      close();
    },
    onFocus: (e: FocusEvent<HTMLElement>) => {
      (childProps.onFocus as ((e: FocusEvent) => void) | undefined)?.(e);
      open(e.currentTarget);
    },
    onBlur: (e: FocusEvent) => {
      (childProps.onBlur as ((e: FocusEvent) => void) | undefined)?.(e);
      close();
    },
    'aria-describedby':
      [childProps['aria-describedby'] as string | undefined, tooltipId].filter(Boolean).join(' '),
  });

  return (
    <>
      {anchor}
      {mounted && (
        <div
          ref={bubbleRef}
          id={tooltipId}
          role="tooltip"
          className={shown ? 'tooltip-bubble show' : 'tooltip-bubble'}
          style={{
            position: 'fixed',
            top: pos?.top ?? -9999,
            left: pos?.left ?? -9999,
            visibility: pos === null ? 'hidden' : 'visible',
          }}
        >
          {content}
        </div>
      )}
    </>
  );
}
