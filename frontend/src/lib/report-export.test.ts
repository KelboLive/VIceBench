// @vitest-environment jsdom
/**
 * report-export — PNG rasterization (via mocked `html-to-image`), standalone
 * HTML serialization (stylesheet inlining + escaping), and the file-name
 * sanitizer. The actual save-dialog round trip is exercised through the
 * mocked `api`, not a real Tauri backend.
 */
import { describe, expect, it, vi, beforeEach } from 'vitest';

const { toPngMock, exportReportPngDialogMock, exportReportHtmlDialogMock } = vi.hoisted(() => ({
  toPngMock: vi.fn(),
  exportReportPngDialogMock: vi.fn(),
  exportReportHtmlDialogMock: vi.fn(),
}));
vi.mock('html-to-image', () => ({ toPng: toPngMock }));
vi.mock('./api', () => ({
  api: {
    exportReportPngDialog: exportReportPngDialogMock,
    exportReportHtmlDialog: exportReportHtmlDialogMock,
  },
}));

import { buildStandaloneHtml, capturePngBytes, exportReportHtml, exportReportPng } from './report-export';

beforeEach(() => {
  toPngMock.mockReset();
  exportReportPngDialogMock.mockReset();
  exportReportHtmlDialogMock.mockReset();
});

describe('capturePngBytes', () => {
  it('decodes the data URL html-to-image returns into raw PNG bytes', async () => {
    // "AB" base64-encodes to "QUI=" — a tiny, exact fixture to check the
    // byte-for-byte decode instead of trusting a real PNG's magic bytes.
    toPngMock.mockResolvedValue('data:image/png;base64,QUI=');
    const node = document.createElement('div');
    const bytes = await capturePngBytes(node);
    expect(Array.from(bytes)).toEqual([65, 66]); // 'A', 'B'
    expect(toPngMock).toHaveBeenCalledWith(node, { pixelRatio: 2 });
  });
});

describe('buildStandaloneHtml', () => {
  it('embeds the node\'s current markup and escapes the title', async () => {
    const node = document.createElement('div');
    node.className = 'card';
    node.textContent = 'Downtown chase';
    const html = buildStandaloneHtml(node, 'Scene <X> & "co-op"');
    expect(html).toContain('<!DOCTYPE html>');
    expect(html).toContain('Downtown chase');
    expect(html).toContain('class="card"');
    expect(html).toContain('Scene &lt;X&gt; &amp; &quot;co-op&quot;');
    expect(html).not.toContain('<X>');
  });

  it('inlines accessible stylesheet rules so the file has no external refs', async () => {
    const style = document.createElement('style');
    style.textContent = '.report-test-marker { color: red; }';
    document.head.appendChild(style);
    try {
      const html = buildStandaloneHtml(document.createElement('div'), 'T');
      expect(html).toContain('.report-test-marker');
    } finally {
      style.remove();
    }
  });
});

describe('exportReportPng / exportReportHtml', () => {
  it('suggests a sanitized "<name>.png" file name', async () => {
    toPngMock.mockResolvedValue('data:image/png;base64,QQ==');
    exportReportPngDialogMock.mockResolvedValue(undefined);
    await exportReportPng(document.createElement('div'), 'Downtown: Chase/Ch.3?');
    expect(exportReportPngDialogMock).toHaveBeenCalledWith(
      expect.any(Array),
      'Downtown- Chase-Ch.3-.png',
    );
  });

  it('suggests a sanitized "<name>.html" file name', async () => {
    exportReportHtmlDialogMock.mockResolvedValue(undefined);
    await exportReportHtml(document.createElement('div'), 'Build A vs B', 'title');
    expect(exportReportHtmlDialogMock).toHaveBeenCalledWith(expect.any(String), 'Build A vs B.html');
  });

  it('falls back to a generic name when the given name is blank', async () => {
    toPngMock.mockResolvedValue('data:image/png;base64,QQ==');
    exportReportPngDialogMock.mockResolvedValue(undefined);
    await exportReportPng(document.createElement('div'), '   ');
    expect(exportReportPngDialogMock).toHaveBeenCalledWith(expect.any(Array), 'vicebench-report.png');
  });
});
