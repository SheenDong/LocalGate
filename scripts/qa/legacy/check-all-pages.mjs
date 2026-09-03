import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

// Page-specific selector maps (proto -> dev)
const pageChecks = {
  overview: {
    '.overview-scene': '.overview-scene',
    '.scene-stats': '.overview-stats--instrument',
    '.analytics': '.overview-analytics',
    '.overview-scene__top span': '.overview-scene__title span',
    '.overview-scene__top h2': '.overview-scene__title h2',
    '.topology': '.overview-topology',
  },
  providers: {
    '.provider-stage': '.provider-stage',
    '.stage-head': '.provider-stage__intro',
    '.stage-count': '.provider-stage__count',
    '.provider-cards': '.provider-object-list',
    '.provider-card': '.provider-object',
  },
  clients: {
    '.client-workbench': '.client-focus-layout',
    '.client-focus': '.client-focus-card',
    '.client-focus-head': '.client-focus-identity',
    '.client-focus-footer': '.client-focus-footer',
  },
  requests: {
    '.request-workbench': '.request-workbench',
    '.filters': '.request-filters',
    '.select-field': '.request-filter-select',
    '.request-table': '.request-table',
    '.table-head': '.request-table__head',
    '.request-pagination': '.request-pagination',
  },
  usage: {
    '.usage-total': '.usage-total',
    '.usage-total__main': '.usage-total__main',
    '.usage-total__main strong': '.usage-total__main strong',
    '.usage-total__fact': '.usage-total__fact',
    '.balance-tray': '.balance-rows',
  },
  settings: {
    '.settings-tray': '.settings-tray',
    '.endpoint-form-card': '.endpoint-form-card',
  },
};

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
      borderRadius: cs.borderRadius,
      width: Math.round(r.width),
      height: Math.round(r.height),
      padding: cs.padding,
      margin: cs.margin,
      gap: cs.gap,
      display: cs.display,
      gridCols: cs.gridTemplateColumns.substring(0, 60),
    };
  }, sel);
}

for (const [pageKey, selMap] of Object.entries(pageChecks)) {
  console.log(`\n=== ${pageKey.toUpperCase()} ===`);
  
  const pctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const ppage = await pctx.newPage();
  await ppage.goto(`${PROTO}#${pageKey}`, { waitUntil: 'networkidle' });
  await ppage.waitForTimeout(500);
  
  const dctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const dpage = await dctx.newPage();
  await dpage.goto(`${DEV}#${pageKey}`, { waitUntil: 'networkidle' });
  await dpage.waitForTimeout(1000);
  
  for (const [protoSel, devSel] of Object.entries(selMap)) {
    const p = await getStyle(ppage, protoSel);
    const d = await getStyle(dpage, devSel);
    
    if (!p && !d) { console.log(`  ${protoSel} -> ${devSel}: both missing`); continue; }
    if (!p) { console.log(`  ${protoSel}: proto missing`); continue; }
    if (!d) { console.log(`  ${devSel}: dev missing (no data)`); continue; }
    
    const diffs = [];
    for (const key of ['bg', 'borderRadius', 'fontSize', 'fontFamily', 'gap', 'gridCols', 'display', 'padding']) {
      if (p[key] && d[key] && p[key] !== d[key]) {
        diffs.push(`${key}: proto="${p[key]}" dev="${d[key]}"`);
      }
    }
    // Width/height with tolerance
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
