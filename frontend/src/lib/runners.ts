import type { RunnerOption } from './api.generated';

/** The layers VIceBench is made for. Any other one is additional: described in
 * `layers.json`, and only used by someone who picks it. */
const INTEGRATED = new Set(['vodka', 'larpmorebetter', 'larpcity', 'darner']);

export const isIntegrated = (id: string): boolean => INTEGRATED.has(id);

/** A layer in a picker. The backend lists the integrated ones first. */
export const runnerChoice = (o: RunnerOption): { value: string; label: string } => ({
  value: o.id,
  label: isIntegrated(o.id) ? o.display_name : `${o.display_name} (additional)`,
});
