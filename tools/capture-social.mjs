import puppeteer from 'puppeteer-core';
import { mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

// Env overrides so a clean clone can point at a different Chrome or output dir.
const CHROME = process.env.CHROME_PATH || 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';
const OUT = process.env.OUT_DIR ||
  path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'assets', 'screenshots');

mkdirSync(OUT, { recursive: true });

const here = path.dirname(fileURLToPath(import.meta.url));
const browser = await puppeteer.launch({
  executablePath: CHROME,
  headless: true,
  args: ['--no-sandbox', '--disable-gpu'],
});
// Everything that can throw runs inside this try, with the browser close
// moved to `finally`, so a failure here can never leave the headless Chrome
// process orphaned.
try {
  const page = await browser.newPage();
  // GitHub's social preview canvas: 1280x640 at 1x.
  await page.setViewport({ width: 1280, height: 640, deviceScaleFactor: 1 });
  await page.goto(pathToFileURL(path.join(here, 'social-preview.html')).href, { waitUntil: 'load' });
  // The card's inline script draws the sparkline synchronously; a beat lets fonts settle.
  await new Promise((r) => setTimeout(r, 300));
  await page.screenshot({ path: path.join(OUT, 'social-preview.png') });
} finally {
  await browser.close();
}
console.log('captured social-preview');
