import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const DEV = 'http://127.0.0.1:1420/';
const browser = await chromium.launch({ headless: true, channel: 'chrome' });

const ctx = await browser.newContext({ viewport: { width: 1000, height: 600 }, deviceScaleFactor: 1 });
const page = await ctx.newPage();
await page.goto(DEV, { waitUntil: 'networkidle' });
await page.waitForTimeout(1500);

const data = await page.evaluate(() => {
  const scene = document.querySelector('.overview-scene');
  const stats = document.querySelector('.overview-stats--instrument');
  const analytics = document.querySelector('.overview-analytics');
  const dock = document.querySelector('.sidebar--dock');
  
  function rect(el) {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { w: Math.round(r.width), h: Math.round(r.height), x: Math.round(r.x), y: Math.round(r.y) };
  }
  
  return {
    dock: { w: rect(dock)?.w, bg: dock ? getComputedStyle(dock).backgroundColor : null },
    scene: { rect: rect(scene), bg: scene ? getComputedStyle(scene).backgroundColor : null },
    stats: { rect: rect(stats), bg: stats ? getComputedStyle(stats).backgroundColor : null, parent: stats?.parentElement?.className },
    analytics: { rect: rect(analytics), bg: analytics ? getComputedStyle(analytics).backgroundColor : null },
    overflow: {
      scrollW: document.documentElement.scrollWidth,
      clientW: document.documentElement.clientWidth,
    }
  };
});

console.log(JSON.stringify(data, null, 2));

await ctx.close();
await browser.close();
