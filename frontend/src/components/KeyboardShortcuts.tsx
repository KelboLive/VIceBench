/**
 * The keyboard-shortcuts reference panel — a "?" entry point (reachable
 * from any tab via the rail, or by pressing `?` itself while not typing in
 * a field) that opens a `Modal` listing every global hotkey VIceBench
 * currently has bound.
 *
 * The bindings themselves are never hardcoded here. Every entry reads its
 * key name from the matching `*_hotkey_label` field already on `AppState`
 * (see `commands.rs`) — the same resolved labels `Scenes.tsx`/`hud.tsx` use
 * for their own inline hints — so a remap in App Settings (or a future
 * default change) shows up here with no second list to keep in sync.
 * `null` means that hotkey is currently unset/disabled, shown as such
 * rather than omitted (an unset hotkey is still something the user might
 * want to know they can turn on).
 */
import { useEffect, useState, type ReactElement } from 'react';
import { Modal } from './Modal';
import { useStore } from '../state';

/** True while focus sits in something that wants its own `?` keystroke
 * (a text field, or anything contenteditable) — the same kind of guard the
 * app's other global hotkeys don't need (those are OS-level registrations
 * that fire whether or not VIceBench's window has focus at all), but this
 * one listens in the DOM, so typing a literal "?" into a field must win. */
function isTypingTarget(el: Element | null): boolean {
  if (!el) return false;
  if (el instanceof HTMLElement && el.isContentEditable) return true;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT';
}

/** One hotkey row: a plain-English action plus the live label backing it.
 * `keys` mirrors the `hotkey_label.split(' + ')` convention `Scenes.tsx`
 * already uses, so a combo like "Ctrl + Insert" renders as two `<kbd>`s. */
interface ShortcutRow {
  action: string;
  description: string;
  keys: string[] | null;
}

interface ShortcutGroup {
  title: string;
  rows: ShortcutRow[];
}

function splitLabel(label: string | null): string[] | null {
  return label === null ? null : label.split(' + ');
}

function ShortcutKeys({ keys }: { keys: string[] | null }): ReactElement {
  if (keys === null) {
    return <span className="group-sub">Not set</span>;
  }
  return (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
      {keys.map((k, i) => (
        <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
          {i > 0 && <span>+</span>}
          <kbd>{k}</kbd>
        </span>
      ))}
    </span>
  );
}

/** The "?" rail button + its modal, as one self-contained unit — the rail
 * just renders this, with no shortcuts state or data of its own to wire
 * up. */
export function KeyboardShortcutsEntry(): ReactElement {
  const [open, setOpen] = useState(false);

  // Global "?" to open the panel from anywhere — matches Shift+/ on a US
  // layout, the conventional "show shortcuts" key. Skipped while the user is
  // typing (see `isTypingTarget`), so "?" still types normally in a field.
  // No guard against the modal already being open: `setOpen(true)` is a
  // no-op then, and Escape (handled by `Modal` itself) closes it.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== '?' || e.ctrlKey || e.altKey || e.metaKey) return;
      if (isTypingTarget(document.activeElement)) return;
      e.preventDefault();
      setOpen(true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <>
      <button
        type="button"
        className="tab shortcuts-entry"
        aria-label="Keyboard shortcuts"
        title="Keyboard shortcuts (?)"
        onClick={() => setOpen(true)}
      >
        <svg
          width={16}
          height={16}
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth={1.8}
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <circle cx="12" cy="12" r="9" />
          <path d="M9.5 9.3a2.5 2.5 0 1 1 3.5 2.3c-.9.5-1 1-1 1.9" />
          <path d="M12 16.8h.01" />
        </svg>
        Shortcuts
      </button>
      {open && <KeyboardShortcutsModal onClose={() => setOpen(false)} />}
    </>
  );
}

export function KeyboardShortcutsModal({ onClose }: { onClose: () => void }): ReactElement {
  const { state } = useStore();

  const groups: ShortcutGroup[] = state
    ? [
        {
          title: 'This panel',
          rows: [
            {
              action: 'Open keyboard shortcuts',
              description: 'Opens this panel from anywhere in VIceBench.',
              keys: ['?'],
            },
          ],
        },
        {
          title: 'Scene recording',
          rows: [
            {
              action: 'Start / stop recording',
              description:
                'Starts or stops a scene recording without needing VIceBench focused.',
              keys: splitLabel(state.hotkey_label),
            },
          ],
        },
        {
          title: 'Freecam camera path',
          rows: [
            {
              action: 'Add camera waypoint',
              description:
                "Adds a camera waypoint to the freecam flythrough currently being authored.",
              keys: splitLabel(state.cam_waypoint_hotkey_label),
            },
            {
              action: 'Undo last waypoint',
              description: 'Removes the most recently added camera waypoint.',
              keys: splitLabel(state.undo_cam_waypoint_hotkey_label),
            },
            {
              action: 'Lengthen last leg',
              description: `Lengthens the last stop's leg duration by ${state.leg_nudge_step_ms} ms.`,
              keys: splitLabel(state.cam_waypoint_leg_increase_hotkey_label),
            },
            {
              action: 'Shorten last leg',
              description: `Shortens the last stop's leg duration by ${state.leg_nudge_step_ms} ms.`,
              keys: splitLabel(state.cam_waypoint_leg_decrease_hotkey_label),
            },
          ],
        },
        {
          title: 'In the game',
          rows: [
            {
              action: 'Open the in-game menu',
              description: 'Record, build camera routes, travel and set up scenes. Also stops a recording.',
              keys: splitLabel(state.config.game_menu_hotkey?.trim() || null),
            },
          ],
        },
        {
          title: 'HUD overlay',
          rows: [
            {
              action: 'Toggle HUD overlay',
              description: 'Shows or hides the HUD overlay without needing VIceBench focused.',
              keys: splitLabel(state.hud_hotkey_label),
            },
            {
              action: 'Expand / collapse Freecam tile',
              description:
                "Expands or collapses the HUD overlay's Freecam tile between a compact status and its detailed view.",
              keys: splitLabel(state.freecam_overlay_detail_hotkey_label),
            },
          ],
        },
      ]
    : [];

  return (
    <Modal
      title="Keyboard shortcuts"
      onClose={onClose}
      footer={
        <button type="button" className="btn ghost" onClick={onClose}>
          Close
        </button>
      }
    >
      <div className="card shortcuts-card">
        <h2 className="shortcuts-title">Keyboard shortcuts</h2>
      {!state && <p className="group-sub">Loading…</p>}
      {state && (
        <div className="shortcuts-groups">
          {groups.map(group => (
            <div key={group.title} className="shortcuts-group">
              <h3>{group.title}</h3>
              <table className="shortcuts-table">
                <tbody>
                  {group.rows.map(row => (
                    <tr key={row.action}>
                      <td>
                        <div>{row.action}</div>
                        <div className="group-sub">{row.description}</div>
                      </td>
                      <td style={{ textAlign: 'right', whiteSpace: 'nowrap' }}>
                        <ShortcutKeys keys={row.keys} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ))}
          <p className="group-sub">
            Unset or unwanted hotkeys can be bound (or rebound) from App settings.
          </p>
        </div>
      )}
      </div>
    </Modal>
  );
}
