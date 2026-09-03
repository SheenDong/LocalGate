import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';
const W = 1280, H = 800;

const PAGES = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

const browser = await chromium.launch({ headless: true, channel: 'chrome' });
const outDir = path.resolve('screenshots/compare');

// Proto
const pctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 2 });
const ppage = await pctx.newPage();
await ppage.goto(PROTO, { waitUntil: 'networkidle' });
await ppage.waitForTimeout(500);
for (const { key } of PAGES) {
  await ppage.evaluate((r) => { const b = document.querySelector(`[data-route="${r}"]`); if (b) b.click(); }, key);
  await ppage.waitForTimeout(400);
  await ppage.screenshot({ path: path.join(outDir, `proto-${key}-1280x800.png`) });
}
await pctx.close();

// Dev
const dctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 2 });
const dpage = await dctx.newPage();
await dpage.goto(DEV, { waitUntil: 'networkidle' });
await dpage.waitForTimeout(1500);
for (const { label, key } of PAGES) {
  await dpage.click(`[title="${label}"]`);
  await dpage.waitForTimeout(1000);
  await dpage.screenshot({ path: path.join(outDir, `dev-${key}-1280x800.png`) });
}
await dctx.close();

await browser.close();

// Build comparison HTML
const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
body { margin:0; background:#222; font-family:system-ui; color:#eee; }
h1 { padding:20px; margin:0; font-size:18px; }
.section { margin-bottom:24px; }
.section h2 { padding:8px 20px; margin:0; font-size:14px; color:#aaa; }
img { display:block; width:100%; height:auto; }
.label { display:flex; gap:8px; padding:4px 20px; font-size:12px; color:#888; }
.label span { flex:1; }
</style></head><body>
<h1>原型 (左) vs 生产代码 (右) — 1280×800</h1>
${PAGES.map(p => `<div class="section">
  <h2>${p.label}</h2>
  <div class="label"><span>原型</span><span style="width:4px;background:#999"></span><span>生产代码</span></div>
  <img src="sidebyside-${p.key}-1280x800.png" alt="${p.label}"/>
</div>`).join('')}
</body></html>`;

fs.writeFileSync(path.join(outDir, 'comparison-1280x800.html'), html);
console.log('Done. Comparison page: screenshots/compare/comparison-1280x800.html');
