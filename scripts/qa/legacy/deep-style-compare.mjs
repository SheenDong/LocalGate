import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';
const W = 1280, H = 800;

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

async function getStyles(page, selectors) {
  return await page.evaluate((sels) => {
    const results = {};
    for (const [name, sel] of Object.entries(sels)) {
      const el = document.querySelector(sel);
      if (!el) { results[name] = null; continue; }
      const cs = getComputedStyle(el);
      const rect = el.getBoundingClientRect();
      results[name] = {
        bg: cs.backgroundColor,
        color: cs.color,
        fontSize: cs.fontSize,
        fontWeight: cs.fontWeight,
        fontFamily: cs.fontFamily.substring(0, 40),
        borderRadius: cs.borderRadius,
        padding: cs.padding,
        gap: cs.gap,
        width: Math.round(rect.width) + 'px',
        height: Math.round(rect.height) + 'px',
        display: cs.display,
        gridCols: cs.gridTemplateColumns,
        minHeight: cs.minHeight,
        border: cs.borderBottom,
      };
    }
    return results;
  }, selectors);
}

const props = ['background-color', 'color', 'font-size', 'font-weight', 'font-family', 'border-radius', 'padding', 'gap', 'width', 'height', 'display', 'grid-template-columns', 'min-height', 'border-bottom'];

// Map proto selectors to dev selectors for each page
const pageMaps = {
  overview: {
    proto: {
      scene: '.overview-scene',
      stat: '.overview-stats',
      statLabel: '.overview-stats dt',
      statValue: '.overview-stats dd strong',
      gateway: '.overview-gateway',
      chart: '.chart-panel',
      bars: '.bars',
      eventList: '.event-list',
      eventRow: '.event-row',
    },
    dev: {
      scene: '.overview-scene',
      stat: '.overview-stats',
      statLabel: '.overview-stats dt',
      statValue: '.overview-stats dd strong',
      gateway: '.overview-gateway',
      chart: '.chart-panel',
      bars: '.bars',
      eventList: '.event-list',
      eventRow: '.event-row',
    }
  },
  providers: {
    proto: {
      stage: '.provider-stage',
      stageIntro: '.provider-stage__intro',
      stageCount: '.provider-stage__count',
      card: '.provider-card',
      cardIdentity: '.provider-identity',
      cardName: '.provider-identity strong',
      protocolPill: '.protocol-pill',
      protocolMark: '.protocol-pill i',
      balance: '.provider-balance',
      balanceStrong: '.provider-balance strong',
    },
    dev: {
      stage: '.provider-stage',
      stageIntro: '.provider-stage__intro',
      stageCount: '.provider-stage__count',
      card: '.provider-object',
      cardIdentity: '.provider-object__identity',
      cardName: '.provider-object__identity strong',
      protocolPill: '.provider-object__protocol',
      protocolMark: '.provider-protocol-mark',
      balance: '.provider-object__balance',
      balanceStrong: '.provider-object__balance strong',
    }
  },
  requests: {
    proto: {
      workbench: '.request-workbench',
      filters: '.filters',
      filterSelect: '.select-field',
      table: '.request-table',
      tableHead: '.table-head',
      tableRow: '.table-row:not(.table-head)',
      tableRowStrong: '.table-row:not(.table-head) strong',
    },
    dev: {
      workbench: '.request-workbench',
      filters: '.request-filters',
      filterSelect: '.request-filter-select',
      table: '.request-table',
      tableHead: '.request-table__head',
      tableRow: '.request-table__row',
      tableRowStrong: '.request-table__row strong',
    }
  },
  usage: {
    proto: {
      total: '.usage-total',
      totalMain: '.usage-total__main',
      totalMainStrong: '.usage-total__main strong',
      totalFact: '.usage-total__fact',
      totalFactStrong: '.usage-total__fact strong',
      balanceTray: '.balance-tray',
      balanceRow: '.balance-row',
      balanceRowValue: '.balance-row__value strong',
      providerAvatar: '.provider-avatar',
    },
    dev: {
      total: '.usage-total',
      totalMain: '.usage-total__main',
      totalMainStrong: '.usage-total__main strong',
      totalFact: '.usage-total__fact',
      totalFactStrong: '.usage-total__fact strong',
      balanceTray: '.balance-rows',
      balanceRow: '.balance-row',
      balanceRowValue: '.balance-row__value strong',
      providerAvatar: '.provider-avatar',
    }
  },
  settings: {
    proto: {
      tray: '.settings-tray',
      trayItem: '.settings-tray button',
      formCard: '.endpoint-form-card',
      formLabel: '.endpoint-form-row label',
    },
    dev: {
      tray: '.settings-tray',
      trayItem: '.settings-tray button',
      formCard: '.endpoint-form-card',
      formLabel: '.endpoint-form-row label',
    }
  },
  clients: {
    proto: {
      workbench: '.client-workbench',
      focus: '.client-focus',
      focusHead: '.client-focus-head',
      focusIdentity: '.client-identity',
      focusName: '.client-identity h2',
      focusProtocol: '.client-protocol',
      focusFooter: '.client-focus-footer',
      focusFooterStrong: '.client-focus-footer strong',
      modelArea: '.client-model-area',
      modelHead: '.client-model-head',
      modelRow: '.client-model-row',
      routingWorkbench: '.routing-workbench',
    },
    dev: {
      workbench: '.client-focus-layout',
      focus: '.client-focus-card',
      focusHead: '.client-focus-identity',
      focusIdentity: '.client-focus-client',
      focusName: '.client-focus-client-copy h2',
      focusProtocol: '.client-focus-protocol',
      focusFooter: '.client-focus-footer',
      focusFooterStrong: '.client-focus-footer strong',
      modelArea: '.client-focus-models',
      modelHead: '.client-focus-models-head',
      modelRow: '.client-focus-model-row',
      routingWorkbench: '.routing-workbench',
    }
  },
};

for (const [pageKey, map] of Object.entries(pageMaps)) {
  console.log(`\n=== ${pageKey.toUpperCase()} ===`);
  
  // Proto
  const pctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1 });
  const ppage = await pctx.newPage();
  await ppage.goto(`${PROTO}#${pageKey}`, { waitUntil: 'networkidle' });
  await ppage.waitForTimeout(500);
  const protoStyles = await getStyles(ppage, map.proto);
  await pctx.close();
  
  // Dev
  const dctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1 });
  const dpage = await dctx.newPage();
  await dpage.goto(`${DEV}#${pageKey}`, { waitUntil: 'networkidle' });
  await dpage.waitForTimeout(1000);
  const devStyles = await getStyles(dpage, map.dev);
  await dctx.close();
  
  for (const [name] of Object.entries(map.proto)) {
    const p = protoStyles[name];
    const d = devStyles[name];
    if (!p && !d) { console.log(`  ${name}: both missing`); continue; }
    if (!p) { console.log(`  ${name}: proto missing`); continue; }
    if (!d) { console.log(`  ${name}: dev missing (expected - no data)`); continue; }
    
    const diffs = [];
    for (const key of ['bg', 'color', 'fontSize', 'fontWeight', 'fontFamily', 'borderRadius', 'gap', 'display', 'gridCols', 'minHeight']) {
      if (p[key] && d[key] && p[key] !== d[key]) {
        diffs.push(`${key}: proto=${p[key]} dev=${d[key]}`);
      }
    }
    // Size diffs (allow 2px tolerance)
    if (p.width && d.width) {
      const pw = parseInt(p.width); const dw = parseInt(d.width);
      if (Math.abs(pw - dw) > 5) diffs.push(`width: proto=${p.width} dev=${d.width}`);
    }
    if (p.height && d.height) {
      const ph = parseInt(p.height); const dh = parseInt(d.height);
      if (Math.abs(ph - dh) > 10) diffs.push(`height: proto=${p.height} dev=${d.height}`);
    }
    
    if (diffs.length > 0) {
      console.log(`  ${name}:`);
      for (const diff of diffs) console.log(`    ${diff}`);
    } else {
      console.log(`  ${name}: MATCH`);
    }
  }
}

await browser.close();
