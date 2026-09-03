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
    result._rect = { w: Math.round(rect.width), h: Math.round(rect.height) };
    return result;
  }, { sel: selector, ps: props });
}

const props = [
  'display', 'grid-template-columns', 'gap', 'padding', 'min-height',
  'border-radius', 'background-color', 'font-size', 'font-weight',
  'font-family', 'color', 'align-items', 'text-align', 'width', 'height',
];

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
];

// Page-specific selector mappings: proto -> dev
const pageSelectors = {
  providers: [
    { name: 'stage', proto: '.provider-stage', dev: '.provider-stage' },
    { name: 'card', proto: '.provider-card', dev: '.provider-object' },
    { name: 'identity', proto: '.provider-identity', dev: '.provider-object__identity' },
    { name: 'identity-strong', proto: '.provider-identity strong', dev: '.provider-object__identity strong' },
    { name: 'protocol-pill', proto: '.protocol-pill', dev: '.provider-object__protocol' },
    { name: 'protocol-mark', proto: '.protocol-pill i', dev: '.provider-protocol-mark' },
    { name: 'balance', proto: '.provider-balance', dev: '.provider-object__balance' },
    { name: 'balance-strong', proto: '.provider-balance strong', dev: '.provider-object__balance strong' },
  ],
  requests: [
    { name: 'workbench', proto: '.request-workbench', dev: '.request-workbench' },
    { name: 'filters', proto: '.filters', dev: '.request-filters' },
    { name: 'table-head', proto: '.table-row.table-head', dev: '.request-table__head' },
    { name: 'table-row', proto: '.table-row:not(.table-head)', dev: '.request-table__row' },
  ],
  usage: [
    { name: 'value-stage', proto: '.value-stage', dev: '.usage-total' },
    { name: 'value-main', proto: '.value-main', dev: '.usage-total__main' },
    { name: 'value-main-strong', proto: '.value-main strong', dev: '.usage-total__main strong' },
    { name: 'value-fact-strong', proto: '.value-fact strong', dev: '.usage-total__fact strong' },
    { name: 'balance-tray', proto: '.balance-tray', dev: '.balance-rows' },
    { name: 'balance-row', proto: '.balance-row', dev: '.balance-row' },
  ],
  clients: [
    { name: 'workbench', proto: '.client-workbench', dev: '.client-focus-layout' },
    { name: 'focus', proto: '.client-focus', dev: '.client-focus-card' },
    { name: 'console', proto: '.client-console', dev: '.client-side-console' },
    { name: 'switcher', proto: '.client-switcher', dev: '.client-switcher-row' },
    { name: 'footer', proto: '.client-focus-footer', dev: '.client-focus-footer' },
    { name: 'footer-strong', proto: '.client-focus-footer strong', dev: '.client-focus-footer strong' },
  ],
};

const protoPage = await browser.newPage({ viewport: { width: W, height: H } });
await protoPage.goto(PROTO, { waitUntil: 'networkidle' });

const devPage = await browser.newPage({ viewport: { width: W, height: H } });
await devPage.goto(DEV, { waitUntil: 'networkidle' });
await devPage.waitForTimeout(500);

for (const route of routes) {
  await protoPage.click(`[data-route="${route.key}"]`).catch(() => {});
  await protoPage.waitForTimeout(200);
  if (route.key !== 'overview') {
    await devPage.click(`[aria-label="${route.label}"]`).catch(async () => {
      await devPage.click(`[title="${route.label}"]`).catch(() => {});
    });
    await devPage.waitForTimeout(500);
  }

  const selectors = pageSelectors[route.key];
  if (!selectors) continue;

  console.log(`\n=== ${route.key.toUpperCase()} ===`);
  for (const s of selectors) {
    const ps = await getStyles(protoPage, s.proto, props);
    const ds = await getStyles(devPage, s.dev, props);
    if (!ps) { console.log(`  ${s.name}: PROTO NOT FOUND (${s.proto})`); continue; }
    if (!ds) { console.log(`  ${s.name}: DEV NOT FOUND (${s.dev})`); continue; }
    const diffs = [];
    for (const p of props) {
      // Normalize for comparison
      const pv = (ps[p] || '').trim();
      const dv = (ds[p] || '').trim();
      if (pv !== dv) diffs.push(`    ${p}: proto="${pv}" dev="${dv}"`);
    }
    if (diffs.length > 0) {
      console.log(`  ${s.name}:`);
      diffs.forEach(d => console.log(d));
    } else {
      console.log(`  ${s.name}: MATCH`);
    }
  }
}

await protoPage.close();
await devPage.close();
await browser.close();
