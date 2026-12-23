// @vitest-environment jsdom
/**
 * ReportFrameChart — the interactive frame-time chart embedded in
 * `ReportCard`. Checks the live React rendering (all three view modes
 * present, toggle + hover work), and — via `buildStandaloneHtml`, following
 * `ReportChrome.test.tsx`'s export-freeze precedent — that the embedded data
 * script and injected vanilla-JS survive the freeze and actually still work
 * with no React: loads the exported markup into a detached container, evals
 * the injected script the way a real browser would on page load, and
 * simulates a toggle click + a hover to confirm the JS, not just its
 * presence as text, keeps the chart interactive.
 */
import { describe, expect, it, afterEach } from 'vitest';
import { render } from '@testing-library/react';
import { fireEvent } from '@testing-library/react';

import { ReportFrameChart } from './ReportFrameChart';
import { buildStandaloneHtml } from '../lib/report-export';

const DATA = [16, 17, 20, 15, 30, 16, 18, 22];

describe('ReportFrameChart', () => {
  it('renders an empty, hidden svg for empty data without throwing', () => {
    const { container } = render(<ReportFrameChart data={[]} />);
    const svg = container.querySelector('svg') as SVGSVGElement;
    expect(svg).toBeInTheDocument();
    expect(svg).toHaveAttribute('aria-hidden', 'true');
  });

  it('renders all three view modes, a toggle, and the embedded data script', () => {
    const { container } = render(<ReportFrameChart data={DATA} />);
    const svgs = container.querySelectorAll('[data-rfc-svg]');
    expect(Array.from(svgs).map(s => s.getAttribute('data-rfc-svg'))).toEqual(['flow', 'bars', 'dots']);
    // Flow is the default: visible, the others hidden.
    expect((svgs[0] as HTMLElement).style.display).toBe('block');
    expect((svgs[1] as HTMLElement).style.display).toBe('none');
    expect((svgs[2] as HTMLElement).style.display).toBe('none');

    const buttons = container.querySelectorAll('[data-rfc-mode]');
    expect(Array.from(buttons).map(b => b.textContent)).toEqual(['Flow', 'Bars', 'Dots']);

    const dataScript = container.querySelector('script.rfc-data');
    expect(dataScript).not.toBeNull();
    const parsed = JSON.parse(dataScript!.textContent ?? '');
    expect(parsed.values).toEqual(DATA);
    expect(parsed.width).toBe(372);
    expect(parsed.height).toBe(64);
    expect(typeof parsed.lo).toBe('number');
    expect(typeof parsed.hi).toBe('number');
  });

  it('(live React) toggles view mode and shows a hover tooltip', () => {
    const { container } = render(<ReportFrameChart data={DATA} />);
    const barsBtn = Array.from(container.querySelectorAll('[data-rfc-mode]')).find(
      b => b.getAttribute('data-rfc-mode') === 'bars',
    )!;
    fireEvent.click(barsBtn);
    const barsSvg = container.querySelector('[data-rfc-svg="bars"]') as HTMLElement;
    const flowSvg = container.querySelector('[data-rfc-svg="flow"]') as HTMLElement;
    expect(barsSvg.style.display).toBe('block');
    expect(flowSvg.style.display).toBe('none');

    barsSvg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 372, height: 64 }) as DOMRect;
    fireEvent.mouseMove(barsSvg, { clientX: 186 });
    const tip = container.querySelector('.rfc-tip') as HTMLElement;
    expect(tip.style.display).toBe('block');
    expect(tip.textContent).toMatch(/^#\d+ · \d+\.\d{2} ms$/);
  });

  describe('exported standalone HTML (no React)', () => {
    afterEach(() => {
      document.body.innerHTML = '';
    });

    it('round-trips the chart markup and keeps the toggle + hover working via the injected script', () => {
      const { container } = render(<ReportFrameChart data={DATA} />);
      const node = container.firstElementChild as HTMLElement;
      const html = buildStandaloneHtml(node, 'Frame chart export check');

      expect(html).toContain('data-report-chart');
      expect(html).toContain('script.rfc-data');

      // Parse the exported document and transplant it into this test's real
      // document — innerHTML never auto-executes <script>s (same as a
      // browser), so the injected snippet is pulled out and eval'd
      // separately, exactly as a browser would on first parsing the page.
      const parsed = new DOMParser().parseFromString(html, 'text/html');
      const scripts = Array.from(parsed.querySelectorAll('body > script'));
      const chartScript = scripts.find(s => s.getAttribute('type') !== 'application/json');
      expect(chartScript).toBeTruthy();

      const bodyWithoutScripts = parsed.body.cloneNode(true) as HTMLElement;
      bodyWithoutScripts.querySelectorAll('script').forEach(s => s.remove());
      document.body.innerHTML = bodyWithoutScripts.innerHTML;

      // Re-attach the data script (innerHTML drops <script> content in some
      // DOM implementations) so the chart element under test has it back.
      const chart = document.querySelector('[data-report-chart]') as HTMLElement;
      if (!chart.querySelector('script.rfc-data')) {
        const dataScript = parsed.querySelector('script.rfc-data') as HTMLScriptElement;
        const clone = document.createElement('script');
        clone.setAttribute('type', 'application/json');
        clone.className = 'rfc-data';
        clone.textContent = dataScript.textContent;
        chart.appendChild(clone);
      }

      expect(chart.querySelectorAll('[data-rfc-svg]')).toHaveLength(3);
      expect(chart.querySelector('script.rfc-data')?.textContent).toContain('"values"');

      new Function(chartScript!.textContent ?? '')();

      const dotsBtn = Array.from(chart.querySelectorAll('[data-rfc-mode]')).find(
        b => b.getAttribute('data-rfc-mode') === 'dots',
      ) as HTMLElement;
      fireEvent.click(dotsBtn);
      const dotsSvg = chart.querySelector('[data-rfc-svg="dots"]') as HTMLElement;
      const flowSvg = chart.querySelector('[data-rfc-svg="flow"]') as HTMLElement;
      expect(dotsSvg.style.display).toBe('block');
      expect(flowSvg.style.display).toBe('none');
      expect(dotsBtn.classList.contains('on')).toBe(true);
      expect(dotsBtn.getAttribute('aria-pressed')).toBe('true');

      dotsSvg.getBoundingClientRect = () => ({ left: 0, top: 0, width: 372, height: 64 }) as DOMRect;
      fireEvent.mouseMove(dotsSvg, { clientX: 0 });
      const tip = chart.querySelector('.rfc-tip') as HTMLElement;
      expect(tip.style.display).toBe('block');
      expect(tip.textContent).toContain(`${DATA[0].toFixed(2)} ms`);

      fireEvent.mouseLeave(dotsSvg);
      expect(tip.style.display).toBe('none');
    });
  });
});
