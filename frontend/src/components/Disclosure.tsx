/**
 * The collapsible disclosure head + body every group card shares: the caret,
 * the title (and optional muted subtitle), the a11y-critical toggle block
 * (`role=button` + `tabIndex` + `aria-expanded` + Enter/Space handler), and
 * the body wrapper the `.group-card.collapsed` CSS hides. It used to be
 * hand-written at eight sites — an a11y fix needed eight edits — so it lives
 * here once.
 *
 * Two variants:
 * - `card` (default): the full `.card group-card` treatment, 14px padding.
 * - `nested`: the tighter bordered panel (`.group-card.nested`) used inside
 *   another card or as a standalone in-flow panel; add `mt-12` via
 *   `className` when content sits above it.
 */
import type { ReactElement, ReactNode } from 'react';

export function Disclosure(props: {
  title: string;
  /** Short muted line shown next to the title (e.g. "{n} settings, …"). */
  subtitle?: string;
  /** Optional leading glyph before the title (e.g. a group's icon). Purely
   *  decorative — omitted by every caller that doesn't pass one. */
  icon?: ReactNode;
  /** True while the body is hidden. */
  collapsed: boolean;
  onToggle: () => void;
  /** 'card' = full card treatment; 'nested' = the tighter bordered variant. */
  variant?: 'card' | 'nested';
  /** Extra classes on the outer container (e.g. 'mt-12' for spacing). */
  className?: string;
  children: ReactNode;
}): ReactElement {
  const nested = props.variant === 'nested';
  const base = nested ? 'group-card nested' : 'card group-card';
  const outer = [base, props.className, props.collapsed ? 'collapsed' : '']
    .filter(part => part !== '')
    .join(' ');
  return (
    <div className={outer}>
      <div
        className="group-head clickable"
        role="button"
        tabIndex={0}
        aria-expanded={props.collapsed ? 'false' : 'true'}
        onClick={props.onToggle}
        onKeyDown={e => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            props.onToggle();
          }
        }}
      >
        <span className="caret" aria-hidden="true">
          <svg
            width="12"
            height="12"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          >
            <polyline points="6 9 12 15 18 9" />
          </svg>
        </span>
        {props.icon !== undefined && (
          <span className="group-head-icon" aria-hidden="true">
            {props.icon}
          </span>
        )}
        <h3>{props.title}</h3>
        {props.subtitle !== undefined && <span className="muted group-sub">{props.subtitle}</span>}
      </div>
      <div className="group-body">{props.children}</div>
    </div>
  );
}