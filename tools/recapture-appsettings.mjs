import puppeteer from 'puppeteer-core';
import { mkdirSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// Env overrides so a clean clone can point at a different Chrome, dev server, or output dir.
const CHROME = process.env.CHROME_PATH || 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';
const BASE = process.env.BASE_URL || 'http://localhost:5173';
const OUT = process.env.OUT_DIR ||
  path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'assets', 'screenshots');

mkdirSync(OUT, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const browser = await puppeteer.launch({
  executablePath: CHROME,
  headless: true,
  args: ['--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1', '--window-size=1600,900'],
});
// Everything that can throw runs inside this try, with the browser close
// moved to `finally`, so a failure here (including the evaluate() that
// throws when the HUD card isn't found) can never leave the
// headless Chrome process orphaned.
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1600, height: 900, deviceScaleFactor: 1 });

  // 'load', not 'networkidle0': the dev server's HMR WebSocket stays open and
  // puppeteer counts open WebSockets, so networkidle0 never fires. The
  // waitForFunction + sleep below are what actually settle the page.
  await page.goto(`${BASE}/?demo=1`, { waitUntil: 'load', timeout: 30000 });
  await page.waitForFunction(() => !!document.querySelector('#tab-dashboard'), { timeout: 20000 });
  await sleep(1200);

  const d = await page.$('[aria-label="Dismiss getting started"]');
  if (d) { await d.click(); await sleep(400); }

  await page.click('#tab-app');
  await sleep(700);
  await page.evaluate(() => {
    [...document.querySelectorAll('.as-tabs button')].find((b) => b.textContent === 'HUD').click();
  });
  await sleep(300);

  // Scroll the HUD card into view within the scrolling <main>.
  const info = await page.evaluate(() => {
    const h3s = [...document.querySelectorAll('h3')];
    const hud = h3s.find((h) => h.textContent.trim() === 'HUD in the game');
    const card = hud && hud.closest('.card');
    if (!card) throw new Error('HUD card not found in App settings');
    card.scrollIntoView({ block: 'start' });
    const r = card.getBoundingClientRect();
    return { top: Math.round(r.top), height: Math.round(r.height) };
  });
  console.log('hud card:', JSON.stringify(info));
  await sleep(500);

  await page.screenshot({ path: path.join(OUT, 'app-settings.png') });
  console.log('captured app-settings (HUD page)');
} finally {
  await browser.close();
}
