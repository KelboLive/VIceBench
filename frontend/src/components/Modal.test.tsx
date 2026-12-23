// @vitest-environment jsdom
/**
 * Modal — the shared dialog chrome (backdrop, Escape-to-close,
 * click-outside-to-close, focus trap). `ReportModal`'s own tests cover the
 * report-specific footer; this just covers the chrome itself.
 */
import { describe, expect, it, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';

import { Modal } from './Modal';

describe('Modal', () => {
  it('renders its title, children and footer', () => {
    render(
      <Modal title="Example dialog" onClose={() => {}} footer={<button type="button">Footer action</button>}>
        <p>Body content</p>
      </Modal>,
    );
    expect(screen.getByRole('dialog', { name: 'Example dialog' })).toBeInTheDocument();
    expect(screen.getByText('Body content')).toBeInTheDocument();
    expect(screen.getByText('Footer action')).toBeInTheDocument();
  });

  it('closes on Escape', () => {
    const onClose = vi.fn();
    render(
      <Modal title="T" onClose={onClose}>
        <p>Body</p>
      </Modal>,
    );
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('closes on a click on the backdrop, but not on a click inside the body', () => {
    const onClose = vi.fn();
    render(
      <Modal title="T" onClose={onClose}>
        <p>Body</p>
      </Modal>,
    );
    fireEvent.click(screen.getByText('Body'));
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('dialog'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stops listening for Escape after unmount', () => {
    const onClose = vi.fn();
    const { unmount } = render(
      <Modal title="T" onClose={onClose}>
        <p>Body</p>
      </Modal>,
    );
    unmount();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('focuses the first focusable element on open', () => {
    render(
      <Modal title="T" onClose={() => {}} footer={<button type="button">Footer action</button>}>
        <button type="button">First</button>
        <button type="button">Second</button>
      </Modal>,
    );
    expect(document.activeElement).toBe(screen.getByText('First'));
  });

  it('Tab from the last focusable element wraps to the first', () => {
    render(
      <Modal title="T" onClose={() => {}} footer={<button type="button">Last</button>}>
        <button type="button">First</button>
        <button type="button">Middle</button>
      </Modal>,
    );
    screen.getByText('Last').focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(document.activeElement).toBe(screen.getByText('First'));
  });

  it('Shift+Tab from the first focusable element wraps to the last', () => {
    render(
      <Modal title="T" onClose={() => {}} footer={<button type="button">Last</button>}>
        <button type="button">First</button>
        <button type="button">Middle</button>
      </Modal>,
    );
    screen.getByText('First').focus();
    fireEvent.keyDown(window, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(screen.getByText('Last'));
  });

  it('a single focusable element keeps focus on Tab without throwing', () => {
    render(
      <Modal title="T" onClose={() => {}}>
        <button type="button">Only</button>
      </Modal>,
    );
    const only = screen.getByText('Only');
    expect(document.activeElement).toBe(only);
    expect(() => fireEvent.keyDown(window, { key: 'Tab' })).not.toThrow();
    expect(document.activeElement).toBe(only);
  });

  it('restores focus to the trigger element on close', () => {
    render(<button type="button">Trigger</button>);
    const trigger = screen.getByText('Trigger');
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    const { unmount } = render(
      <Modal title="T" onClose={() => {}}>
        <button type="button">Inside</button>
      </Modal>,
    );
    expect(document.activeElement).toBe(screen.getByText('Inside'));

    unmount();
    expect(document.activeElement).toBe(trigger);
  });
});
