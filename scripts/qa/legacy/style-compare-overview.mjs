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

const overviewSelectors = [
  { name: 'scene', proto: '.overview-scene', dev: '.overview-scene' },
  { name: 'scene-title', proto: '.overview-scene__title h2', dev: '.overview-scene__title h2' },
  { name: 'scene-state', proto: '.overview-scene__state', dev: '.overview-scene__state' },
  { name: 'gateway-hud', proto: '.gateway-hud', dev: '.overview-gateway-hud' },
  { name: 'gateway-hud-label', proto: '.gateway-hud__label', dev: '.overview-gateway-hud__label' },
  { name: 'topology', proto: '.topology', dev: '.overview-topology' },
  { name: 'node', proto: '.node', dev: '.overview-node' },
  { name: 'node-icon', proto: '.node img', dev: '.overview-node-icon' },
  { name: 'node-strong', proto: '.node strong', dev: '.overview-node strong' },
  { name: 'stats-instrument', proto: '.scene-stats--instrument article', dev: '.overview-stats--instrument article' },
];

const protoPage = await browser.newPage({ viewport: { width: W, height: H } });
await protoPage.goto(PROTO, { waitUntil: 'networkidle' });
// Overview is the default page
await protoPage.click(`[data-route="overview"]`).catch(() => {});

const devPage = await browser.newPage({ viewport: { width: W, height: H } });
await devPage.goto(DEV, { waitUntil: 'networkidle' });
await devPage.waitForTimeout(500);

console.log('\n=== OVERVIEW ===');
for (const s of overviewSelectors) {
  const ps = await getStyles(protoPage, s.proto, props);
  const ds = await getStyles(devPage, s.dev, props);
  if (!ps) { console.log(`  ${s.name}: PROTO NOT FOUND (${s.proto})`); continue; }
  if (!ds) { console.log(`  ${s.name}: DEV NOT FOUND (${s.dev})`); continue; }
  const diffs = [];
  for (const p of props) {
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

await protoPage.close();
await devPage.close();
await browser.close();
