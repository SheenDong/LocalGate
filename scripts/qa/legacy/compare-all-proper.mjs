import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

const pageChecks = {
  overview: {
    '.overview-scene': '.overview-scene',
    '.scene-stats': '.overview-stats--instrument',
    '.analytics': '.overview-analytics',
  },
  providers: {
    '.provider-stage': '.provider-stage',
    '.stage-head': '.provider-stage__intro',
    '.stage-count': '.provider-stage__count',
    '.provider-cards': '.provider-object-list',
    '.provider-card': '.provider-object',
    '.provider-identity': '.provider-object__identity',
    '.protocol-pill': '.provider-object__protocol',
    '.provider-balance': '.provider-object__balance',
  },
  clients: {
    '.client-workbench': '.client-focus-layout',
    '.client-focus': '.client-focus-card',
    '.client-focus-head': '.client-focus-identity',
    '.client-model-area': '.client-focus-models',
    '.client-focus-footer': '.client-focus-footer',
    '.routing-workbench': '.routing-workbench',
  },
  requests: {
    '.request-workbench': '.request-workbench',
    '.filters': '.request-filters',
    '.select-field': '.request-filter-select',
    '.request-table': '.request-table',
    '.table-head': '.request-table__head',
    '.table-row:not(.table-head)': '.request-table__row',
  },
  usage: {
    '.usage-total': '.usage-total',
    '.usage-total__main': '.usage-total__main',
    '.usage-total__main strong': '.usage-total__main strong',
    '.usage-total__fact': '.usage-total__fact',
    '.balance-tray': '.balance-rows',
    '.balance-row': '.balance-row',
  },
  settings: {
    '.settings-tray': '.settings-tray',
  },
};

async function navigateProto(page, route) {
  await page.evaluate((r) => {
    const btn = document.querySelector(`[data-route="${r}"]`);
    if (btn) btn.click();
  }, route);
  await page.waitForTimeout(500);
}

async function navigateDev(page, label) {
  await page.click(`[title="${label}"]`);
  await page.waitForTimeout(1000);
}

async function getStyle(page, sel) {
  return await page.evaluate((s) => {
    const el = document.querySelector(s);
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
      padding: cs.padding,
      margin: cs.margin,
      gap: cs.gap,
      display: cs.display,
      gridCols: cs.gridTemplateColumns.substring(0, 80),
      boxShadow: cs.boxShadow.substring(0, 50),
    };
  }, sel);
}

const pageLabels = {
  overview: '运行总览', providers: '供应商', clients: '客户端接入',
  requests: '请求记录', usage: '用量与余额', settings: '设置',
};

for (const [pageKey, selMap] of Object.entries(pageChecks)) {
  console.log(`\n=== ${pageKey.toUpperCase()} ===`);
  
  const pctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const ppage = await pctx.newPage();
  await ppage.goto(PROTO, { waitUntil: 'networkidle' });
  await ppage.waitForTimeout(500);
  await navigateProto(ppage, pageKey);
  
  const dctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const dpage = await dctx.newPage();
  await dpage.goto(DEV, { waitUntil: 'networkidle' });
  await dpage.waitForTimeout(1500);
  await navigateDev(dpage, pageLabels[pageKey]);
  
  for (const [protoSel, devSel] of Object.entries(selMap)) {
    const p = await getStyle(ppage, protoSel);
    const d = await getStyle(dpage, devSel);
    
    if (!p && !d) { console.log(`  ${protoSel} -> ${devSel}: both missing`); continue; }
    if (!p) { console.log(`  ${protoSel}: proto missing`); continue; }
    if (!d) { console.log(`  ${devSel}: dev missing (no data)`); continue; }
    
    const diffs = [];
    for (const key of ['bg', 'borderRadius', 'fontSize', 'fontFamily', 'fontWeight', 'gap', 'gridCols', 'display', 'boxShadow']) {
      if (p[key] && d[key] && p[key] !== d[key]) {
        diffs.push(`${key}: proto="${p[key]}" dev="${d[key]}"`);
      }
    }
    if (Math.abs(p.width - d.width) > 10) diffs.push(`width: proto=${p.width} dev=${d.width}`);
    if (Math.abs(p.height - d.height) > 15) diffs.push(`height: proto=${p.height} dev=${d.height}`);
    
    if (diffs.length) {
      console.log(`  ${protoSel} -> ${devSel}:`);
      diffs.forEach(x => console.log(`    ${x}`));
    } else {
      console.log(`  ${protoSel} -> ${devSel}: MATCH`);
    }
  }
  
  await pctx.close();
  await dctx.close();
}

await browser.close();
