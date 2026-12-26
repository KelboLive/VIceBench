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
// Where the drive in the map picture goes, in pixels of the window.
const MAP_POINTS = [
  [1352, 520],
  [1010, 300],
  [1030, 640],
];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const browser = await puppeteer.launch({
  executablePath: CHROME,
  headless: true,
  args: [
    '--no-sandbox',
    '--disable-gpu',
    '--hide-scrollbars',
    '--force-device-scale-factor=1',
    '--window-size=1600,900',
  ],
});

let failures = 0;

// Everything that can throw (page.goto/waitForFunction/evaluate/click/...)
// runs inside this try, with the browser close moved to `finally`, so a
// failure here can never leave the headless Chrome process orphaned.
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1600, height: 900, deviceScaleFactor: 1 });

  const shot = async (name) => {
    await page.screenshot({ path: path.join(OUT, `${name}.png`) });
    console.log('captured', name);
  };

  const tryShot = async (name, fn) => {
    try {
      await fn();
    } catch (err) {
      failures += 1;
      console.error('FAILED', name, err.message);
    }
  };

  // ---- Main app (six tabs) ----
  // 'load', not 'networkidle0': the dev server's HMR WebSocket stays open and
  // puppeteer counts open WebSockets, so networkidle0 never fires. The
  // waitForFunction + sleep below are what actually settle the page.
  await page.goto(`${BASE}/?demo=1`, { waitUntil: 'load', timeout: 30000 });
  await page.waitForFunction(() => !!document.querySelector('#tab-dashboard'), { timeout: 20000 });
  // Let the demo telemetry pump populate stat tiles + frame graph.
  await sleep(1600);

  // Dismiss the first-run "Getting started" banner for clean, feature-focused shots.
  const dismiss = await page.$('[aria-label="Dismiss getting started"]');
  if (dismiss) {
    await dismiss.click();
    await sleep(450);
    console.log('dismissed onboarding banner');
  }

  // The demo always has an update waiting, which isn't news about this version.
  await page.addStyleTag({ content: '.update-notice { display: none !important; }' });

  await tryShot('dashboard', () => shot('dashboard'));

  const tabShots = [
    ['scenes', 'scenes'],
    ['history', 'history'],
    ['ab', 'tests'],
    ['game', 'game-settings'],
    ['app', 'app-settings'],
  ];
  for (const [id, name] of tabShots) {
    await tryShot(name, async () => {
      await page.click(`#tab-${id}`);
      await sleep(700); // let the tab body render
      await shot(name);
    });
  }

  // ---- The map, with a drive on it ----
  await tryShot('map', async () => {
    const press = (label) =>
      page.evaluate((text) => {
        const found = [...document.querySelectorAll('button')].find((b) => b.textContent.includes(text));
        if (!found) throw new Error(`no "${text}" button`);
        found.click();
      }, label);
    await page.click('#tab-scenes');
    await sleep(400);
    await press('New scene');
    await sleep(400);
    await press('Plan a drive');
    await sleep(1500);
    // From the beach across to the mainland, and down through the city.
    await page.mouse.move(1180, 460);
    for (let i = 0; i < 4; i += 1) {
      await page.mouse.wheel({ deltaY: -240 });
      await sleep(150);
    }
    for (const [x, y] of MAP_POINTS) {
      await page.mouse.click(x, y);
      await sleep(500);
    }
    await page.mouse.move(300, 860); // off the map, so nothing is highlighted
    await sleep(500);
    await shot('map');
  });

  // ---- HUD overlay ----
  await tryShot('hud', async () => {
    // 'load' not 'networkidle0' — same HMR-WebSocket reason as the main goto above.
    await page.goto(`${BASE}/hud.html?demo=1`, { waitUntil: 'load', timeout: 30000 });
    await page.waitForFunction(() => !!document.querySelector('.hud'), { timeout: 20000 });
    await sleep(1600); // telemetry pump populates the run tiles
    const hudEl = await page.$('.hud');
    if (hudEl) {
      await hudEl.screenshot({ path: path.join(OUT, 'hud.png') });
      console.log('captured hud (element)');
    } else {
      await shot('hud');
    }
  });
} finally {
  await browser.close();
}

if (failures > 0) {
  console.error(`${failures} capture(s) failed`);
  process.exit(1);
}
console.log('done');
