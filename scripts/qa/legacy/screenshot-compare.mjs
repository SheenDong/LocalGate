import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';
const OUT = '/Users/leo/Documents/VibeCoding/LLM_Router/screenshots/compare';
const W = 1280, H = 800;

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

// Screenshot prototype
const protoPage = await browser.newPage({ viewport: { width: W, height: H } });
await protoPage.goto(PROTO, { waitUntil: 'networkidle' });
for (const r of routes) {
  await protoPage.click(`[data-route="${r.key}"]`).catch(() => {});
  await protoPage.waitForTimeout(300);
  await protoPage.screenshot({ path: `${OUT}/proto-${r.key}-${W}x${H}.png` });
  console.log(`proto ${r.key} done`);
}
await protoPage.close();

// Screenshot dev server - use nav buttons, not URL routing
const devPage = await browser.newPage({ viewport: { width: W, height: H } });
await devPage.goto(DEV, { waitUntil: 'networkidle' });
await devPage.waitForTimeout(500);
// Take overview screenshot (default page)
await devPage.screenshot({ path: `${OUT}/dev-overview-${W}x${H}.png` });
console.log('dev overview done');
// Click nav buttons for other pages
for (let i = 1; i < routes.length; i++) {
  const r = routes[i];
  // Click the nav button by its aria-label or title
  await devPage.click(`[aria-label="${r.label}"]`).catch(async () => {
    // Fallback: click by title
    await devPage.click(`[title="${r.label}"]`).catch(() => {});
  });
  await devPage.waitForTimeout(500);
  await devPage.screenshot({ path: `${OUT}/dev-${r.key}-${W}x${H}.png` });
  console.log(`dev ${r.key} done`);
}
await devPage.close();

await browser.close();
console.log('all done');
