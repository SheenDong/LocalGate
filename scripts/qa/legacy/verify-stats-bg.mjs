import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const DEV = 'http://127.0.0.1:1420/';
const browser = await chromium.launch({ headless: true, channel: 'chrome' });

const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
const page = await ctx.newPage();
await page.goto(DEV, { waitUntil: 'networkidle' });
await page.waitForTimeout(1500);

const statsBg = await page.evaluate(() => {
  const el = document.querySelector('.overview-stats--instrument');
  if (!el) return 'not found';
  return getComputedStyle(el).backgroundColor;
});

console.log('overview-stats--instrument background:', statsBg);

// Also check if stats are inside the scene
const statsParent = await page.evaluate(() => {
  const el = document.querySelector('.overview-stats--instrument');
  if (!el) return 'not found';
  return el.parentElement?.className;
});
console.log('stats parent:', statsParent);

// Check analytics background
const analyticsBg = await page.evaluate(() => {
  const el = document.querySelector('.overview-analytics');
  if (!el) return 'not found';
  return getComputedStyle(el).backgroundColor;
});
console.log('overview-analytics background:', analyticsBg);

await ctx.close();
await browser.close();
