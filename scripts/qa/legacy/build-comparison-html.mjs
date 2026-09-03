const fs = require('fs');
const path = require('path');

const dir = 'screenshots/compare';
const sizes = ['1000x600', '1280x800', '1600x1000'];
const pages = [
  { key: 'overview', label: '运行总览' },
  { key: 'providers', label: '供应商' },
  { key: 'clients', label: '客户端接入' },
  { key: 'requests', label: '请求记录' },
  { key: 'usage', label: '用量与余额' },
  { key: 'settings', label: '设置' },
];

for (const size of sizes) {
  const sections = pages.map(p => {
    const img = `sidebyside-${p.key}-${size}.png`;
    if (!fs.existsSync(path.join(dir, img))) return '';
    return `<div class="section">
      <h2>${p.label}</h2>
      <div class="label"><span>原型</span><span style="width:3px;background:#666"></span><span>生产代码</span></div>
      <img src="${img}" alt="${p.label}"/>
    </div>`;
  }).join('');

  const html = `<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
body { margin:0; background:#1a1a2e; font-family:system-ui; color:#eee; }
h1 { padding:20px; margin:0; font-size:18px; }
.section { margin-bottom:24px; }
.section h2 { padding:8px 20px; margin:0; font-size:14px; color:#aaa; }
img { display:block; width:100%; height:auto; }
.label { display:flex; gap:4px; padding:4px 20px; font-size:12px; color:#888; }
.label span { flex:1; }
</style></head><body>
<h1>原型 (左) vs 生产代码 (右) — ${size}</h1>
${sections}
</body></html>`;

  fs.writeFileSync(path.join(dir, `comparison-${size}.html`), html);
  console.log(`Created comparison-${size}.html`);
}
