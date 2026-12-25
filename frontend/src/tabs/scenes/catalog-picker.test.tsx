// @vitest-environment jsdom
/**
 * CatalogPickerModal — the vehicle/weapon catalog picker. Covers the parts
 * that replace the old blind-typed-name UX: search filtering, category
 * filtering, the resolvable/capture-only visual split, keyboard nav, and
 * that "Use for this scene" vs "Give/Spawn now" fire the right callback
 * (and that a capture-only row offers neither).
 */
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';

import { CatalogPickerModal, type CatalogPickerItem } from './catalog-picker';

const ROWS: CatalogPickerItem[] = [
  { key: '0:tempesta', name: 'tempesta', label: 'Tempesta', category: 'Super', meta: null, resolvable: true },
  { key: '1:coquette4', name: 'coquette4', label: 'Coquette D10', category: 'Sports', meta: null, resolvable: true },
  { key: '2:emerus', name: 'emerus', label: 'Emerus', category: 'Super', meta: null, resolvable: false },
];

const focusAppSettings = vi.hoisted(() => vi.fn());
vi.mock('../../state', () => ({ useStore: () => ({ focusAppSettings }) }));

function renderPicker(overrides?: Partial<Parameters<typeof CatalogPickerModal>[0]>) {
  const onClose = vi.fn();
  const onUseForScene = vi.fn();
  const onGiveNow = vi.fn();
  render(
    <CatalogPickerModal
      title="Choose a vehicle"
      noun="vehicle"
      rows={ROWS}
      onClose={onClose}
      onUseForScene={onUseForScene}
      onGiveNow={onGiveNow}
      giveNowLabel="Spawn now"
      giveNowDisabled={false}
      giveNowNeeds={null}
      {...overrides}
    />,
  );
  return { onClose, onUseForScene, onGiveNow };
}

describe('CatalogPickerModal', () => {
  it('renders every row with its category', () => {
    renderPicker();
    expect(screen.getByText('Tempesta')).toBeInTheDocument();
    expect(screen.getByText('Coquette D10')).toBeInTheDocument();
    expect(screen.getByText('Emerus')).toBeInTheDocument();
  });

  it('shows a loading state while rows are null', () => {
    renderPicker({ rows: null });
    expect(screen.getByText('Loading…')).toBeInTheDocument();
  });

  it('search filters by name, label and category substring', async () => {
    renderPicker();
    const search = screen.getByLabelText('Search vehicles');
    fireEvent.change(search, { target: { value: 'coquette' } });
    await waitFor(() => expect(screen.queryByText('Tempesta')).not.toBeInTheDocument());
    expect(screen.getByText('Coquette D10')).toBeInTheDocument();
  });

  it('search matches on category too', async () => {
    renderPicker();
    const search = screen.getByLabelText('Search vehicles');
    fireEvent.change(search, { target: { value: 'sports' } });
    await waitFor(() => expect(screen.queryByText('Tempesta')).not.toBeInTheDocument());
    expect(screen.getByText('Coquette D10')).toBeInTheDocument();
    expect(screen.queryByText('Emerus')).not.toBeInTheDocument();
  });

  it('category buttons filter the list', () => {
    renderPicker();
    fireEvent.click(screen.getByText('Sports · 1'));
    expect(screen.getByText('Coquette D10')).toBeInTheDocument();
    expect(screen.queryByText('Tempesta')).not.toBeInTheDocument();

    fireEvent.click(screen.getByText(/^All/));
    expect(screen.getByText('Tempesta')).toBeInTheDocument();
  });

  it('visually distinguishes a capture-only row from a resolvable one', () => {
    renderPicker();
    const emerusRow = screen.getByText('Emerus').closest('[role="option"]');
    expect(emerusRow).not.toBeNull();
    expect(emerusRow).toHaveClass('catalog-picker-row-muted');
    expect(within(emerusRow as HTMLElement).getByText(/Needs Capture/)).toBeInTheDocument();

    const tempestaRow = screen.getByText('Tempesta').closest('[role="option"]');
    expect(tempestaRow).not.toHaveClass('catalog-picker-row-muted');
    expect(within(tempestaRow as HTMLElement).queryByText(/Needs Capture/)).not.toBeInTheDocument();
  });

  it('a capture-only row offers neither "Use for this scene" nor "Give/Spawn now"', () => {
    renderPicker();
    const emerusRow = screen.getByText('Emerus').closest('[role="option"]') as HTMLElement;
    expect(within(emerusRow).queryByRole('button')).not.toBeInTheDocument();
  });

  it('"Use for this scene" on a resolvable row stamps the name and closes', () => {
    const { onClose, onUseForScene, onGiveNow } = renderPicker();
    const tempestaRow = screen.getByText('Tempesta').closest('[role="option"]') as HTMLElement;
    fireEvent.click(within(tempestaRow).getByText('Use for this scene'));
    expect(onUseForScene).toHaveBeenCalledWith('tempesta');
    expect(onClose).toHaveBeenCalled();
    expect(onGiveNow).not.toHaveBeenCalled();
  });

  it('"Spawn now" on a resolvable row fires the give/spawn callback and keeps the picker open', () => {
    const { onClose, onUseForScene, onGiveNow } = renderPicker();
    const tempestaRow = screen.getByText('Tempesta').closest('[role="option"]') as HTMLElement;
    fireEvent.click(within(tempestaRow).getByText('Spawn now'));
    expect(onGiveNow).toHaveBeenCalledWith('tempesta');
    expect(onUseForScene).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('disables "Spawn now" without its plugin, one click from installing it', () => {
    renderPicker({ giveNowDisabled: true, giveNowNeeds: 'plugin-kerosene' });
    const tempestaRow = screen.getByText('Tempesta').closest('[role="option"]') as HTMLElement;
    const button = within(tempestaRow).getByText('Spawn now');
    expect(button).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Install it' }));
    expect(focusAppSettings).toHaveBeenCalledWith('plugins', 'plugin-kerosene');
  });

  it('ArrowDown then Enter selects the next row and uses it for the scene', () => {
    const { onClose, onUseForScene } = renderPicker();
    const search = screen.getByLabelText('Search vehicles');
    fireEvent.keyDown(search, { key: 'ArrowDown' });
    fireEvent.keyDown(search, { key: 'Enter' });
    expect(onUseForScene).toHaveBeenCalledWith('coquette4');
    expect(onClose).toHaveBeenCalled();
  });

  it('Enter on the initially-focused (first) row uses that row', () => {
    const { onUseForScene } = renderPicker();
    const search = screen.getByLabelText('Search vehicles');
    fireEvent.keyDown(search, { key: 'Enter' });
    expect(onUseForScene).toHaveBeenCalledWith('tempesta');
  });

  it('typing starts at the first match again, and Enter right after picks it', () => {
    const { onUseForScene } = renderPicker();
    const search = screen.getByLabelText('Search vehicles');
    fireEvent.mouseEnter(screen.getByText('Coquette D10').closest('[role="option"]') as HTMLElement);
    fireEvent.change(search, { target: { value: 'e' } });
    expect(screen.getAllByRole('option')[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.change(search, { target: { value: 'coq' } });
    fireEvent.keyDown(search, { key: 'Enter' });
    expect(onUseForScene).toHaveBeenCalledWith('coquette4');
  });

  it('Escape closes the picker', () => {
    const { onClose } = renderPicker();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
  });
});
