import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const SIZES = [
  { w: 1280, h: 800, label: '1280x800' },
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
fs.mkdirSync(outDir, { recursive: true });

for (const { w, h, label } of SIZES) {
  for (const { key } of PAGES) {
    // Prototype
    const pctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
    const ppage = await pctx.newPage();
    await ppage.goto(`${PROTO}#${key}`, { waitUntil: 'networkidle' });
    await ppage.waitForTimeout(500);
    const pShot = path.join(outDir, `proto-${key}-${label}.png`);
    await ppage.screenshot({ path: pShot, fullPage: false });
    await pctx.close();

    // Dev
    const dctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
    const dpage = await dctx.newPage();
    await dpage.goto(`${DEV}#${key}`, { waitUntil: 'networkidle' });
    await dpage.waitForTimeout(1000);
    const dShot = path.join(outDir, `dev-${key}-${label}.png`);
    await dpage.screenshot({ path: dShot, fullPage: false });
    
    // Also grab key computed style data
    const devStyles = await dpage.evaluate(() => {
      const result = {};
      const body = document.body;
      const cs = getComputedStyle(body);
      result.body_bg = cs.backgroundColor;
      
      // Check dock
      const dock = document.querySelector('[class*="dock"], nav[class*="dock"], .app-dock');
      if (dock) {
        const dcs = getComputedStyle(dock);
        result.dock_bg = dcs.backgroundColor;
        result.dock_width = Math.round(dock.getBoundingClientRect().width) + 'px';
      }
      
      // Check main content area
      const main = document.querySelector('[class*="page-viewport"], main, .page-frame');
      if (main) {
        const mcs = getComputedStyle(main);
        result.main_bg = mcs.backgroundColor;
      }
      
      // Check scene/background
      const scene = document.querySelector('[class*="scene"], .overview-scene, .provider-stage');
      if (scene) {
        result.scene_class = scene.className;
        result.scene_bg = getComputedStyle(scene).backgroundColor;
      }
      
      return result;
    });
    
    console.log(`${key} @ ${label}:`, JSON.stringify(devStyles));
    await dctx.close();
  }
}

await browser.close();
console.log('Done. Screenshots saved to screenshots/compare/');
