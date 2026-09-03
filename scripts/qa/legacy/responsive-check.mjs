import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const SIZES = [
  { w: 1000, h: 600, label: '1000x600' },
  { w: 1600, h: 1000, label: '1600x1000' },
];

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

for (const { w, h, label: sizeLabel } of SIZES) {
  // Proto
  const pctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
  const ppage = await pctx.newPage();
  await ppage.goto(PROTO, { waitUntil: 'networkidle' });
  await ppage.waitForTimeout(500);
  for (const { key } of PAGES) {
    await ppage.evaluate((r) => { const b = document.querySelector(`[data-route="${r}"]`); if (b) b.click(); }, key);
    await ppage.waitForTimeout(400);
    await ppage.screenshot({ path: path.join(outDir, `proto-${key}-${sizeLabel}.png`) });
  }
  await pctx.close();

  // Dev
  const dctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
  const dpage = await dctx.newPage();
  await dpage.goto(DEV, { waitUntil: 'networkidle' });
  await dpage.waitForTimeout(1500);
  
  // Check for overflow at each page
  for (const { key, label } of PAGES) {
    await dpage.click(`[title="${label}"]`);
    await dpage.waitForTimeout(800);
    await dpage.screenshot({ path: path.join(outDir, `dev-${key}-${sizeLabel}.png`) });
    
    // Check for horizontal overflow
    const overflow = await dpage.evaluate(() => {
      return {
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth,
        bodyScroll: document.body.scrollWidth,
        bodyClient: document.body.clientWidth,
      };
    });
    if (overflow.scrollWidth > overflow.clientWidth + 2) {
      console.log(`OVERFLOW at ${key} @ ${sizeLabel}: scrollW=${overflow.scrollWidth} clientW=${overflow.clientWidth}`);
    }
  }
  await dctx.close();
  
  // Create side-by-side images
  for (const { key } of PAGES) {
    const proto = path.join(outDir, `proto-${key}-${sizeLabel}.png`);
    const dev = path.join(outDir, `dev-${key}-${sizeLabel}.png`);
    const out = path.join(outDir, `sidebyside-${key}-${sizeLabel}.png`);
    if (fs.existsSync(proto) && fs.existsSync(dev)) {
      const { execSync } = require('child_process');
      try { execSync(`convert "${proto}" -background "#666" -splice 3x0 "${dev}" +append "${out}"`, { stdio: 'pipe' }); } catch {}
    }
  }
  
  console.log(`Done: ${sizeLabel}`);
}

await browser.close();
console.log('All responsive screenshots complete.');
