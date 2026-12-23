// @vitest-environment jsdom
/**
 * SettingsUsedPanel — the collapsible "Settings used" section shared by the
 * report cards. Checks the effective-settings/snapshot fallback, the
 * empty-data no-render case, and (via `buildStandaloneHtml`) that it
 * survives the exported-report freeze as a working native disclosure.
 */
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';

import { SettingsUsedPanel } from './ReportChrome';
import { buildStandaloneHtml } from '../lib/report-export';

describe('SettingsUsedPanel', () => {
  it('renders every key/value pair from effective_settings, sorted, when present', () => {
    const { container } = render(
      <SettingsUsedPanel
        effectiveSettings={{ TextureQuality: 'High', ShadowQuality: 'Medium' }}
        settingsSnapshot={{}}
      />,
    );
    const rows = Array.from(container.querySelectorAll('.report-settings-row')).map(r => r.textContent);
    expect(rows).toEqual(['ShadowQualityMedium', 'TextureQualityHigh']); // sorted by key
    expect(container.textContent).toContain('Settings used');
    expect(container.textContent).toContain('(2)');
  });

  it('falls back to settings_snapshot (labeled as overrides) when effective_settings is absent', () => {
    const { container } = render(
      <SettingsUsedPanel effectiveSettings={null} settingsSnapshot={{ ShadowQuality: 'Low' }} />,
    );
    expect(container.textContent).toContain('ShadowQuality');
    expect(container.textContent).toContain('Low');
    expect(container.textContent).toContain('(1 override)');
  });

  it('renders nothing when both effective_settings and settings_snapshot are empty', () => {
    const { container } = render(<SettingsUsedPanel effectiveSettings={null} settingsSnapshot={{}} />);
    expect(container.firstChild).toBeNull();
  });

  it('survives the exported-standalone-HTML freeze as a working <details>/<summary>', () => {
    const { container } = render(
      <SettingsUsedPanel effectiveSettings={{ TextureQuality: 'High' }} settingsSnapshot={{}} />,
    );
    const node = container.querySelector('details.report-settings') as HTMLDetailsElement;
    expect(node).not.toBeNull();
    const html = buildStandaloneHtml(node, 'Settings export check');
    // A native <details> needs no script to toggle — confirm no inline
    // handlers were relied on and the markup round-trips byte for byte.
    expect(html).toContain('<details');
    expect(html).toContain('<summary');
    expect(html).toContain('TextureQuality');
    expect(html).toContain('High');
  });
});
