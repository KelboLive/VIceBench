// @vitest-environment jsdom
/**
 * SetupHint — the settings.ini-not-found strip: layer name, copy and the
 * CTA that jumps to App settings. Props only, no store.
 */
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

import { SetupHint } from './SetupHint';

describe('SetupHint', () => {
  it('names the layer folder in the hint copy', () => {
    render(<SetupHint layerName="VODKA" onOpenApp={vi.fn()} />);
    expect(screen.getByText('VODKA')).toBeInTheDocument();
    expect(document.querySelector('.setup-hint')).not.toBeNull();
    expect(
      screen.getByText(/VIceBench is looking for your/).closest('.setup-hint'),
    ).not.toBeNull();
  });

  it('the CTA opens App settings when clicked', () => {
    const onOpenApp = vi.fn();
    render(<SetupHint layerName="VODKA" onOpenApp={onOpenApp} />);
    const cta = screen.getByRole('button', { name: /Choose the folder/ });
    expect(cta).toHaveClass('hint-cta');
    cta.click();
    expect(onOpenApp).toHaveBeenCalledTimes(1);
  });
});