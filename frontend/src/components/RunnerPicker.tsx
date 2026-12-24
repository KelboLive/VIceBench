/**
 * The topbar quick switcher: a compact dropdown that shows the compatibility
 * layer in effect and offers Auto-detect plus every registry layer, so the
 * runner can be rotated from any tab without opening App settings. It drives
 * the same `set_runner_pick` command as the App settings dropdown, and stays
 * inert while a benchmark or replay is running — the backend refuses a runner
 * change mid-run anyway (it re-points the monitor at a new target exe), so
 * the picker mirrors that guard instead of letting the click silently warn.
 */
import { runnerChoice } from '../lib/runners';
import { useCallback, useRef, useState } from 'react';
import { api } from '../lib/api';
import type { Runner } from '../lib/types';
import { useLive, useStore } from '../state';
import { Dropdown, type DDOption } from './Dropdown';

export function RunnerPicker() {
  const { state, layerName, applyState, pushToast } = useStore();
  // The mid-run guard reads the live slice (run/playing flags).
  const { live } = useLive();
  const [inFlight, setInFlight] = useState(false);
  // Synchronous re-entry guard: the `inFlight` state lags a click by a render,
  // so a second click in the same frame would slip past it. The ref flips on
  // immediately, so only the first click proceeds.
  const inFlightRef = useRef(false);

  const choose = useCallback(
    async (value: string) => {
      if (inFlightRef.current) return;
      inFlightRef.current = true;
      setInFlight(true);
      try {
        applyState(await api.setRunnerPick(value === '' ? null : (value as Runner)));
      } catch (err) {
        // Command-level `Err` rejects invoke and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('set_runner_pick failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        inFlightRef.current = false;
        setInFlight(false);
      }
    },
    [applyState, pushToast],
  );

  if (state === null) return null;

  // Same option list as the App settings Runner dropdown: Auto-detect first,
  // then every layer in the registry.
  const options: DDOption[] = [
    { value: '', label: 'Auto-detect' },
    ...state.runner.options.map(runnerChoice),
  ];

  return (
    <Dropdown
      value={state.runner.pick ?? ''}
      options={options}
      onChange={v => void choose(v)}
      disabled={inFlight || (live !== null && (live.run !== null || live.playing))}
      ariaLabel="Runner"
      buttonLabel={layerName}
    />
  );
}
