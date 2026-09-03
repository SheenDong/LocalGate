import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const DEV = 'http://127.0.0.1:1420/';
const W = 1280, H = 800;

const browser = await chromium.launch({ headless: true, channel: 'chrome' });
const page = await browser.newPage({ viewport: { width: W, height: H } });
await page.goto(DEV, { waitUntil: 'networkidle' });
await page.waitForTimeout(800);

async function checkColor(x, y, expected, label) {
  const pixel = await page.evaluate(({ x, y }) => {
    const el = document.elementFromPoint(x, y);
    if (!el) return null;
    const cs = getComputedStyle(el);
    return { bg: cs.backgroundColor, tag: el.tagName, cls: (typeof el.className === 'string' ? el.className.split(' ')[0] : '') };
  }, { x, y });
  const expectedRgb = `rgb(${expected[0]}, ${expected[1]}, ${expected[2]})`;
  const match = pixel?.bg === expectedRgb;
  console.log(`  ${match ? 'PASS' : 'FAIL'} ${label}: got=${pixel?.bg} at <${pixel?.tag}.${pixel?.cls}> expected=${expectedRgb}`);
  return match;
}

const routes = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

for (let i = 0; i < routes.length; i++) {
  const r = routes[i];
  if (i > 0) {
    await page.click(`[aria-label="${r.label}"]`).catch(async () => {
      await page.click(`[title="${r.label}"]`).catch(() => {});
    });
    await page.waitForTimeout(600);
  }
  console.log(`\n=== ${r.label} (${r.key}) ===`);

  if (r.key === 'overview') {
    await checkColor(640, 200, [168, 143, 240], 'scene bg (lavender)');
    await checkColor(50, 400, [17, 26, 58], 'dock bg (ink)');
  }
  if (r.key === 'providers') {
    await checkColor(640, 350, [232, 235, 247], 'stage bg (mist)');
  }
  if (r.key === 'clients') {
    await checkColor(400, 400, [17, 26, 58], 'focus card bg (ink)');
    await checkColor(1100, 400, [232, 235, 247], 'side console bg (mist)');
  }
  if (r.key === 'requests') {
    await checkColor(640, 350, [255, 255, 255], 'workbench bg (white)');
    await checkColor(640, 250, [232, 235, 247], 'filters bg (mist)');
  }
  if (r.key === 'usage') {
    await checkColor(640, 200, [222, 213, 250], 'total stage bg (lavender-soft)');
    await checkColor(640, 500, [232, 235, 247], 'balance tray bg (mist)');
  }
  if (r.key === 'settings') {
    await checkColor(640, 300, [232, 235, 247], 'settings tray bg (mist)');
  }
}

await page.close();
await browser.close();
