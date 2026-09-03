import { createRequire } from 'module';
const require = createRequire('/Users/leo/.npm/_npx/e41f203b7505f1fb/');
const { chromium } = require('playwright');

const PROTO = 'file:///Users/leo/Documents/VibeCoding/LLM_Router/docs/design/prototypes/localgate-ziyuan-full-system-v1.html';
const DEV = 'http://127.0.0.1:1420/';

const browser = await chromium.launch({ headless: true, channel: 'chrome' });

async function dumpPage(url, hash, label) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  await page.goto(`${url}#${hash}`, { waitUntil: 'networkidle' });
  await page.waitForTimeout(1000);
  
  const html = await page.evaluate(() => {
    const main = document.querySelector('.main-content, main, [class*="page-viewport"]');
    if (!main) return document.body.innerHTML.substring(0, 2000);
    function dump(el, depth) {
      if (depth > 4) return '';
      let result = '';
      for (const child of el.children) {
        if (child.tagName === 'SCRIPT' || child.tagName === 'STYLE' || child.tagName === 'SVG') continue;
        const cls = child.className && typeof child.className === 'string' ? child.className.substring(0, 70) : '';
        const text = child.childNodes.length === 1 && child.childNodes[0].nodeType === 3 ? child.childNodes[0].textContent.substring(0, 40).trim() : '';
        result += `${'  '.repeat(depth)}<${child.tagName.toLowerCase()}${cls ? ' class="' + cls + '"' : ''}${text ? '>' + text : ''}>\n`;
        if (child.children.length > 0) result += dump(child, depth + 1);
      }
      return result;
    }
    return dump(main, 0);
  });
  
  console.log(`\n=== ${label} ${hash} ===`);
  console.log(html.substring(0, 2000));
  await ctx.close();
}

await dumpPage(PROTO, 'usage', 'PROTO');
await dumpPage(DEV, 'usage', 'DEV');
await browser.close();
