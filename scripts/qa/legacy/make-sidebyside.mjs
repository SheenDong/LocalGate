const { createCanvas, loadImage } = await import('canvas');
const fs = require('fs');
const path = require('path');

const dir = 'screenshots/compare';
const sizes = ['1280x800', '1000x600', '1600x1000'];
const pages = ['overview', 'providers', 'clients', 'requests', 'usage', 'settings'];

// Use sharp instead if canvas isn't available
try {
  const sharp = require('sharp');
  
  for (const size of sizes) {
    for (const page of pages) {
      const protoPath = path.join(dir, `proto-${page}-${size}.png`);
      const devPath = path.join(dir, `dev-${page}-${size}.png`);
      const outPath = path.join(dir, `sidebyside-${page}-${size}.png`);
      
      if (!fs.existsSync(protoPath) || !fs.existsSync(devPath)) continue;
      
      const protoMeta = await sharp(protoPath).metadata();
      const devMeta = await sharp(devPath).metadata();
      
      const gap = 20;
      const totalW = protoMeta.width + devMeta.width + gap;
      const totalH = Math.max(protoMeta.height, devMeta.height);
      
      await sharp({
        create: {
          width: totalW,
          height: totalH,
          channels: 4,
          background: { r: 200, g: 200, b: 200, alpha: 1 }
        }
      })
      .composite([
        { input: protoPath, left: 0, top: 0 },
        { input: devPath, left: protoMeta.width + gap, top: 0 }
      ])
      .png()
      .toFile(outPath);
      
      console.log(`Created ${outPath}`);
    }
  }
} catch (e) {
  console.log('sharp not available, trying canvas...');
  console.error(e.message);
}
