/**
 * Shown only while settings.ini hasn't been detected (no layer folder
 * known yet). It's being looked for in the background; the button is for
 * someone who'd rather choose it.
 */
export function SetupHint({ layerName, onOpenApp }: { layerName: string; onOpenApp: () => void }) {
  return (
    <div className="setup-hint">
      <span className="hint-icon" aria-hidden="true">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          <path d="M3 7a2 2 0 0 1 2-2h4.2a2 2 0 0 1 1.4.6L12 7h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
        </svg>
      </span>
      <span className="hint-text">
        VIceBench is looking for your <b>{layerName}</b> folder. Start the game and it’s found right away, or choose the folder yourself.
      </span>
      <button type="button" className="hint-cta" onClick={onOpenApp}>
        Choose the folder
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round">
          <path d="M5 12h14M13 6l6 6-6 6" />
        </svg>
      </button>
    </div>
  );
}