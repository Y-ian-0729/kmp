// 一次性脚本：SVG → 1024×1024 PNG（方案 D 应用图标源文件）
import { Resvg } from '@resvg/resvg-js';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const svgPath = join(here, '..', 'src-tauri', 'icons', 'icon.svg');
const pngPath = join(here, '..', 'src-tauri', 'icons', 'icon.png');

const svg = readFileSync(svgPath);
const resvg = new Resvg(svg, {
  fitTo: { mode: 'width', value: 1024 },
  background: 'transparent',
});
const png = resvg.render().asPng();
writeFileSync(pngPath, png);
console.log(`✓ wrote ${pngPath} (${png.length} bytes)`);
