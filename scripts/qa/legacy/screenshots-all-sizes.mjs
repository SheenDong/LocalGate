import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';
const OUT = '/Users/leo/Documents/VibeCoding/LLM_Router/screenshots/compare';

const SIZES = [
  { w: 1280, h: 800 },
  { w: 1000, h: 600 },
  { w: 1600, h: 1000 },
];

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

for (const { w, h } of SIZES) {
  const tag = `${w}x${h}`;
  console.log(`\n=== ${tag} ===`);

  // Prototype
  const protoPage = await browser.newPage({ viewport: { width: w, height: h } });
  await protoPage.goto(PROTO, { waitUntil: 'networkidle' });
  for (const r of routes) {
    await protoPage.click(`[data-route="${r.key}"]`).catch(() => {});
    await protoPage.waitForTimeout(300);
    await protoPage.screenshot({ path: `${OUT}/proto-${r.key}-${tag}.png` });
  }
  await protoPage.close();
  console.log(`proto ${tag} done`);

  // Dev
  const devPage = await browser.newPage({ viewport: { width: w, height: h } });
  await devPage.goto(DEV, { waitUntil: 'networkidle' });
  await devPage.waitForTimeout(500);
  await devPage.screenshot({ path: `${OUT}/dev-overview-${tag}.png` });
  for (let i = 1; i < routes.length; i++) {
    const r = routes[i];
    await devPage.click(`[aria-label="${r.label}"]`).catch(async () => {
      await devPage.click(`[title="${r.label}"]`).catch(() => {});
    });
    await devPage.waitForTimeout(500);
    await devPage.screenshot({ path: `${OUT}/dev-${r.key}-${tag}.png` });
  }
  await devPage.close();
  console.log(`dev ${tag} done`);
}

await browser.close();
console.log('\nAll screenshots captured');
