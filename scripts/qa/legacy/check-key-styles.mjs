import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

async function checkPage(url, hash, label) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  await page.goto(`${url}#${hash}`, { waitUntil: 'networkidle' });
  await page.waitForTimeout(1000);
  
  const data = await page.evaluate(() => {
    function info(sel) {
      const el = document.querySelector(sel);
      if (!el) return null;
      const cs = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      return {
        bg: cs.backgroundColor,
        color: cs.color,
        fontSize: cs.fontSize,
        fontFamily: cs.fontFamily.substring(0, 50),
        fontWeight: cs.fontWeight,
        borderRadius: cs.borderRadius,
        width: Math.round(r.width),
        height: Math.round(r.height),
        margin: cs.margin,
        padding: cs.padding,
        boxShadow: cs.boxShadow.substring(0, 40),
      };
    }
    return {
      dock: info('nav, .app-dock, [class*="dock"]'),
      pageHeader: info('.page-header'),
      scene: info('.overview-scene, [class*="overview-scene"]'),
      stats: info('.overview-stats--instrument, .scene-stats, .overview-stats'),
      analytics: info('.overview-analytics, .analytics'),
      topology: info('.overview-topology, .topology'),
    };
  });
  
  console.log(`\n=== ${label} ${hash} ===`);
  for (const [name, val] of Object.entries(data)) {
    if (!val) { console.log(`  ${name}: MISSING`); continue; }
    console.log(`  ${name}: bg=${val.bg} radius=${val.borderRadius} w=${val.width} h=${val.height} margin=${val.margin} boxShadow=${val.boxBoxShadow || val.boxShadow}`);
  }
  await ctx.close();
  return data;
}

const protoData = await checkPage(PROTO, 'overview', 'PROTO');
const devData = await checkPage(DEV, 'overview', 'DEV');

console.log('\n=== DIFFERENCES ===');
for (const key of Object.keys(protoData)) {
  const p = protoData[key];
  const d = devData[key];
  if (!p || !d) continue;
  const diffs = [];
  for (const prop of ['bg', 'borderRadius', 'margin', 'boxShadow']) {
    if (p[prop] !== d[prop]) diffs.push(`${prop}: proto="${p[prop]}" dev="${d[prop]}"`);
  }
  if (diffs.length) {
    console.log(`  ${key}:`);
    diffs.forEach(d => console.log(`    ${d}`));
  }
}

await browser.close();
