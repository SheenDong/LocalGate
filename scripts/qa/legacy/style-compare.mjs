import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';
const W = 1280, H = 800;

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

async function getStyles(page, selector, props) {
  return await page.evaluate(({ sel, ps }) => {
    const el = document.querySelector(sel);
    if (!el) return null;
    const cs = getComputedStyle(el);
    const result = {};
    for (const p of ps) result[p] = cs.getPropertyValue(p);
    const rect = el.getBoundingClientRect();
    result._rect = { w: Math.round(rect.width), h: Math.round(rect.height), x: Math.round(rect.x), y: Math.round(rect.y) };
    return result;
  }, { sel: selector, ps: props });
}

const props = [
  'background-color', 'color', 'font-family', 'font-size', 'font-weight',
  'border-radius', 'padding', 'box-shadow', 'width', 'height',
  'display', 'flex-direction', 'gap', 'grid-template-columns',
  'justify-content', 'align-items', 'margin-top', 'margin-bottom',
];

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

// Shared shell selectors (both proto and dev)
const shellSelectors = {
  dock: { proto: '.dock', dev: '.sidebar--dock' },
  brand: { proto: '.brand', dev: '.sidebar--dock .brand' },
  navButton: { proto: '.nav-button.is-active', dev: '.nav-item.is-active' },
  navLabel: { proto: '.nav-label', dev: '.sidebar--dock .nav-label' },
  dragBar: { proto: '.drag-bar', dev: '.window-drag-bar' },
  pageHeader: { proto: '.page.is-active .page-header', dev: '.page-header' },
  pageHeaderH1: { proto: '.page.is-active .page-header h1', dev: '.page-header h1' },
  mainContent: { proto: '.page.is-active', dev: '.main-content' },
};

const protoPage = await browser.newPage({ viewport: { width: W, height: H } });
await protoPage.goto(PROTO, { waitUntil: 'networkidle' });

const devPage = await browser.newPage({ viewport: { width: W, height: H } });
await devPage.goto(DEV, { waitUntil: 'networkidle' });
await devPage.waitForTimeout(500);

for (const route of routes) {
  // Navigate proto
  await protoPage.click(`[data-route="${route.key}"]`).catch(() => {});
  await protoPage.waitForTimeout(200);
  // Navigate dev
  if (route.key !== 'overview') {
    await devPage.click(`[aria-label="${route.label}"]`).catch(async () => {
      await devPage.click(`[title="${route.label}"]`).catch(() => {});
    });
    await devPage.waitForTimeout(500);
  }

  console.log(`\n=== ${route.key.toUpperCase()} ===`);
  for (const [name, sels] of Object.entries(shellSelectors)) {
    const ps = await getStyles(protoPage, sels.proto, props);
    const ds = await getStyles(devPage, sels.dev, props);
    if (!ps || !ds) { continue; }
    const diffs = [];
    for (const p of props) {
      if (ps[p] !== ds[p]) diffs.push(`    ${p}: proto="${ps[p]}" dev="${ds[p]}"`);
    }
    if (ps._rect.w !== ds._rect.w || ps._rect.h !== ds._rect.h || ps._rect.x !== ds._rect.x || ps._rect.y !== ds._rect.y) {
      diffs.push(`    rect: proto=${JSON.stringify(ps._rect)} dev=${JSON.stringify(ds._rect)}`);
    }
    if (diffs.length > 0) { console.log(`  ${name}:`); diffs.forEach(d => console.log(d)); }
  }
}

await protoPage.close();
await devPage.close();
await browser.close();
