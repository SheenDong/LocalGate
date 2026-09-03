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
    const r = {};
    for (const p of ps) r[p] = cs.getPropertyValue(p);
    const rect = el.getBoundingClientRect();
    r._r = { w: Math.round(rect.width), h: Math.round(rect.height), x: Math.round(rect.x), y: Math.round(rect.y) };
    return r;
  }, { sel: selector, ps: props });
}

const props = ['background-color', 'color', 'font-family', 'font-size', 'font-weight', 'border-radius', 'padding', 'box-shadow', 'width', 'height', 'display', 'gap', 'grid-template-columns', 'justify-content', 'align-items'];

// Overview page elements
const overviewSelectors = {
  'scene': { proto: '.page.is-active .overview-scene', dev: '.overview-scene' },
  'sceneTop': { proto: '.page.is-active .overview-scene__top', dev: '.overview-scene__top' },
  'gateway': { proto: '.page.is-active .gateway-zone', dev: '.overview-gateway-zone' },
  'orbit': { proto: '.page.is-active .gateway-orbit', dev: '.overview-gateway-circle--lime' },
  'orbitAfter': { proto: null, dev: '.overview-gateway-circle--soft' }, // proto uses ::after
  'core': { proto: '.page.is-active .gateway-core', dev: '.overview-gateway-core' },
  'coreH3': { proto: '.page.is-active .gateway-core h3', dev: '.overview-gateway-core h3' },
  'hud': { proto: '.page.is-active .hud', dev: '.overview-gateway-hud' },
  'hudRow': { proto: '.page.is-active .hud-row', dev: '.overview-hud-row' },
  'hudLabel': { proto: '.page.is-active .hud-row span', dev: '.overview-hud-row .overview-hud-label' },
  'hudValue': { proto: '.page.is-active .hud-row strong', dev: '.overview-hud-row .overview-hud-value' },
  'statsBar': { proto: '.page.is-active .stats-bar', dev: '.overview-stats-bar' },
  'statCard': { proto: '.page.is-active .stat', dev: '.overview-stat' },
};

const protoPage = await browser.newPage({ viewport: { width: W, height: H } });
await protoPage.goto(PROTO, { waitUntil: 'networkidle' });
// overview is default active

const devPage = await browser.newPage({ viewport: { width: W, height: H } });
await devPage.goto(DEV, { waitUntil: 'networkidle' });
await devPage.waitForTimeout(500);

console.log('\n=== OVERVIEW CONTENT ===');
for (const [name, sels] of Object.entries(overviewSelectors)) {
  if (!sels.proto && !sels.dev) continue;
  const ps = sels.proto ? await getStyles(protoPage, sels.proto, props) : null;
  const ds = sels.dev ? await getStyles(devPage, sels.dev, props) : null;
  if (!ps && !ds) { console.log(`  ${name}: both not found`); continue; }
  if (!ps) { console.log(`  ${name}: proto not found, dev found`); continue; }
  if (!ds) { console.log(`  ${name}: proto found, dev NOT FOUND`); continue; }
  const diffs = [];
  for (const p of props) {
    if (ps[p] !== ds[p]) diffs.push(`    ${p}: proto="${ps[p]}" dev="${ds[p]}"`);
  }
  if (ps._r.w !== ds._r.w || ps._r.h !== ds._r.h || ps._r.x !== ds._r.x || ps._r.y !== ds._r.y) {
    diffs.push(`    rect: proto=${JSON.stringify(ps._r)} dev=${JSON.stringify(ds._r)}`);
  }
  if (diffs.length > 0) { console.log(`  ${name}:`); diffs.forEach(d => console.log(d)); }
  else { console.log(`  ${name}: MATCH`); }
}

await protoPage.close();
await devPage.close();
await browser.close();
