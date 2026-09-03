import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const DEV = 'http://127.0.0.1:1420/';
const browser = await chromium.launch({ headless: true, channel: 'chrome' });

for (const [w, h, expectedDock] of [[1280, 800, 216], [1000, 600, 88], [1600, 1000, 216]]) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  await page.goto(DEV, { waitUntil: 'networkidle' });
  await page.waitForTimeout(1000);
  const dockWidth = await page.evaluate(() => {
    const dock = document.querySelector('.sidebar--dock, [class*="dock"]');
    return dock ? Math.round(dock.getBoundingClientRect().width) : null;
  });
  const status = dockWidth === expectedDock ? '✓' : '✗';
  console.log(`${w}x${h}: dock=${dockWidth}px (expected ${expectedDock}) ${status}`);
  await ctx.close();
}

await browser.close();
