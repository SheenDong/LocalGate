import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const SIZES = [
  { w: 1280, h: 800, label: '1280x800' },
  { w: 1000, h: 600, label: '1000x600' },
  { w: 1600, h: 1000, label: '1600x1000' },
];

const PAGES = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

const browser = await chromium.launch({ headless: true, channel: 'chrome' });
const outDir = path.resolve('screenshots/compare');
fs.mkdirSync(outDir, { recursive: true });

async function navigateProto(page, routeKey) {
  await page.evaluate((route) => {
    const btn = document.querySelector(`[data-route="${route}"]`);
    if (btn) btn.click();
  }, routeKey);
  await page.waitForTimeout(500);
}

async function navigateDev(page, label) {
  await page.click(`[title="${label}"]`);
  await page.waitForTimeout(1000);
}

for (const { w, h, label: sizeLabel } of SIZES) {
  // Proto: single context, navigate between pages
  const pctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
  const ppage = await pctx.newPage();
  await ppage.goto(PROTO, { waitUntil: 'networkidle' });
  await ppage.waitForTimeout(500);
  
  for (const { key, label } of PAGES) {
    await navigateProto(ppage, key);
    const shot = path.join(outDir, `proto-${key}-${sizeLabel}.png`);
    await ppage.screenshot({ path: shot });
  }
  await pctx.close();
  
  // Dev: single context, navigate between pages
  const dctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
  const dpage = await dctx.newPage();
  await dpage.goto(DEV, { waitUntil: 'networkidle' });
  await dpage.waitForTimeout(1500);
  
  for (const { key, label } of PAGES) {
    await navigateDev(dpage, label);
    const shot = path.join(outDir, `dev-${key}-${sizeLabel}.png`);
    await dpage.screenshot({ path: shot });
  }
  await dctx.close();
  
  console.log(`Done: ${sizeLabel}`);
}

await browser.close();
console.log('All screenshots complete.');
