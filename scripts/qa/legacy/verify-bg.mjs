import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const DEV = 'http://127.0.0.1:1420/';
const W = 1280, H = 800;
const browser = await chromium.launch({ headless: true, channel: 'chrome' });
const page = await browser.newPage({ viewport: { width: W, height: H } });
await page.goto(DEV, { waitUntil: 'networkidle' });
await page.waitForTimeout(800);

async function checkBg(selector, expected, label) {
  const bg = await page.evaluate((sel) => {
    const el = document.querySelector(sel);
    if (!el) return null;
    return getComputedStyle(el).backgroundColor;
  }, selector);
  const match = bg === `rgb(${expected[0]}, ${expected[1]}, ${expected[2]})`;
  console.log(`  ${match ? 'PASS' : 'FAIL'} ${label}: ${bg} (expected rgb(${expected.join(',')}))`);
}

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

for (let i = 0; i < routes.length; i++) {
  const r = routes[i];
  if (i > 0) {
    await page.click(`[aria-label="${r.label}"]`).catch(async () => {
      await page.click(`[title="${r.label}"]`).catch(() => {});
    });
    await page.waitForTimeout(600);
  }
  console.log(`\n=== ${r.label} ===`);

  if (r.key === 'overview') {
    await checkBg('.overview-scene', [168, 143, 240], 'scene bg (lavender)');
    await checkBg('.sidebar--dock', [255, 255, 255], 'dock bg (white)');
    await checkBg('.overview-gateway-channel--openai', [108, 82, 199], 'openai channel (violet)');
  }
  if (r.key === 'providers') {
    await checkBg('.provider-stage', [232, 235, 247], 'stage bg (mist)');
    await checkBg('.provider-object', [255, 255, 255], 'card bg (white)');
    await checkBg('.provider-object__protocol', [248, 248, 252], 'protocol pill bg (surface)');
  }
  if (r.key === 'clients') {
    await checkBg('.client-focus-card', [17, 26, 58], 'focus card bg (ink)');
    await checkBg('.client-side-console', [232, 235, 247], 'side console bg (mist)');
  }
  if (r.key === 'requests') {
    await checkBg('.request-workbench', [255, 255, 255], 'workbench bg (white)');
    await checkBg('.request-filters', [232, 235, 247], 'filters bg (mist)');
    await checkBg('.request-table__head', [255, 255, 255], 'table head bg (white)');
  }
  if (r.key === 'usage') {
    await checkBg('.usage-total', [222, 213, 250], 'total stage bg (lavender-soft)');
    await checkBg('.balance-rows', [232, 235, 247], 'balance tray bg (mist)');
  }
  if (r.key === 'settings') {
    await checkBg('.settings-tray', [232, 235, 247], 'settings tray bg (mist)');
  }
}

await page.close();
await browser.close();
