/**
 * What the vehicle, weapon and location pickers have in common: a search box
 * with the list under it. The arrow keys move through the list from the search
 * box, and Enter picks. The list is long, so only what's in view is drawn.
 */
import { useEffect, useRef, useState, type KeyboardEvent, type ReactElement, type ReactNode } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Modal } from '../../components/Modal';

const ESTIMATED_ROW_HEIGHT = 52;

/** One row of filters: everything, or one group. */
export function PickerFilter({
  all,
  total,
  groups,
  value,
  label = group => group,
  onChange,
}: {
  all: string;
  total: number;
  groups: [string, number][];
  value: string;
  label?: (group: string) => string;
  onChange: (group: string) => void;
}): ReactElement | null {
  if (groups.length < 2) return null;
  return (
    <div className="catalog-picker-categories mt-8">
      {[[all, total] as [string, number], ...groups].map(([group, count]) => (
        <button
          key={group}
          type="button"
          aria-pressed={value === group}
          className={value === group ? 'catalog-picker-category selected' : 'catalog-picker-category'}
          onClick={() => onChange(group)}
        >
          {group === all ? all : label(group)} · {count}
        </button>
      ))}
    </div>
  );
}

export interface PickerRow {
  key: string;
  title: ReactNode;
  meta: ReactNode;
  metaTitle?: string;
  /** Why it can't be picked, when it can't. */
  why: string | null;
  actions: ReactNode;
}

export function Picker<T>({
  title,
  noun,
  placeholder,
  total,
  found,
  search,
  onSearch,
  scope,
  notice,
  filters,
  empty,
  hint,
  show,
  onPick,
  onClose,
}: {
  title: string;
  /** What it lists, in the singular. */
  noun: string;
  placeholder: string;
  /** How many there are, or `null` until they're here. */
  total: number | null;
  found: T[];
  search: string;
  onSearch: (search: string) => void;
  /** Which part of the list is asked for besides the search. */
  scope: string;
  notice?: ReactNode;
  filters: ReactNode;
  empty: string;
  hint: ReactNode;
  show: (item: T) => PickerRow;
  onPick: (item: T) => void;
  onClose: () => void;
}): ReactElement {
  const searchRef = useRef<HTMLInputElement | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  // Another question starts at the first answer again: Enter picks it.
  const asked = `${scope}\n${search}`;
  const [cursor, setCursor] = useState({ asked, at: 0 });
  const at = cursor.asked === asked ? Math.min(cursor.at, Math.max(0, found.length - 1)) : 0;

  const virtualizer = useVirtualizer({
    count: found.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ESTIMATED_ROW_HEIGHT,
    overscan: 10,
    initialRect: { width: 0, height: 420 },
  });
  useEffect(() => {
    scrollRef.current?.scrollTo?.({ top: 0 });
  }, [asked]);
  // The dialog gives the focus to the first thing in it: here that's typing.
  useEffect(() => {
    searchRef.current?.focus();
  }, []);

  // Only the keys scroll the list: under the pointer it has to stay put.
  const moveTo = (to: number) => {
    const next = Math.min(Math.max(to, 0), found.length - 1);
    if (next < 0) return;
    setCursor({ asked, at: next });
    virtualizer.scrollToIndex(next, { align: 'auto' });
  };
  const pick = (item: T) => {
    onPick(item);
    onClose();
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'ArrowDown') moveTo(at + 1);
    else if (e.key === 'ArrowUp') moveTo(at - 1);
    else if (e.key === 'Enter') {
      const item = found.at(at);
      if (item !== undefined && show(item).why === null) pick(item);
    } else return;
    e.preventDefault();
  };

  return (
    <Modal title={title} onClose={onClose}>
      <div className="card catalog-picker">
        <div className="row" style={{ justifyContent: 'space-between', alignItems: 'baseline' }}>
          <h3 className="m-0">{title}</h3>
          <span className="meta-fine">{total === null ? 'Loading…' : `${found.length} of ${total}`}</span>
        </div>
        {notice}
        <input
          ref={searchRef}
          type="text"
          className="catalog-picker-search mt-10"
          placeholder={placeholder}
          value={search}
          onChange={e => onSearch(e.target.value)}
          onKeyDown={onKeyDown}
          aria-label={`Search ${noun}s`}
        />
        {filters}
        <div className="catalog-picker-rows mt-10" ref={scrollRef} role="listbox" aria-label={`${noun} results`}>
          {total !== null && found.length === 0 && (
            <p className="group-sub" style={{ padding: '12px 4px' }}>
              {empty}
            </p>
          )}
          <div style={{ position: 'relative', height: virtualizer.getTotalSize(), width: '100%' }}>
            {virtualizer.getVirtualItems().map(({ index, start }) => {
              const row = show(found[index]);
              return (
                <div
                  key={row.key}
                  ref={virtualizer.measureElement}
                  data-index={index}
                  className="catalog-picker-slot"
                  style={{ transform: `translateY(${start}px)` }}
                >
                  <div
                    role="option"
                    aria-selected={index === at}
                    aria-disabled={row.why !== null}
                    className={[
                      'scene-item catalog-picker-row',
                      index === at && 'selected',
                      row.why !== null && 'catalog-picker-row-muted',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                    // Not on entering: that also happens when a new list turns
                    // up under a pointer that's resting there.
                    onMouseMove={() => {
                      if (index !== at) setCursor({ asked, at: index });
                    }}
                  >
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div className="name" style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {row.title}
                      </div>
                      <div className="meta" title={row.metaTitle}>
                        {row.meta}
                      </div>
                      {row.why !== null && <div className="catalog-picker-capture-note">{row.why}</div>}
                    </div>
                    {row.why === null && (
                      <div className="row" style={{ gap: 6, flexShrink: 0 }}>
                        {row.actions}
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
        <p className="meta-fine mt-8">{hint}</p>
      </div>
    </Modal>
  );
}
