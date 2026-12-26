const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const start = html.indexOf('// Plain JS reference of the same maths');
const code = html.slice(start, html.indexOf('// Self test:', start));
const { REF, refPixel } = new Function(code + 'return { REF, refPixel };')();
const std = {
  normal: (b, s) => s, multiply: (b, s) => b * s, screen: (b, s) => b + s - b * s,
  darken: Math.min, lighten: Math.max, difference: (b, s) => Math.abs(b - s),
  exclusion: (b, s) => b + s - 2 * b * s,
  'hard-light': (b, s) => s <= .5 ? 2 * b * s : 1 - 2 * (1 - b) * (1 - s),
  overlay: (b, s) => b <= .5 ? 2 * b * s : 1 - 2 * (1 - b) * (1 - s)
};
Object.assign(REF, std);
const modes = [...Object.keys(std), 'linear-burn', 'classic-color-burn', 'classic-color-dodge', 'subtract', 'divide',
  'classic-difference', 'linear-light', 'vivid-light', 'pin-light', 'hard-mix', 'darker-color', 'lighter-color',
  'stencil-alpha', 'stencil-luma', 'silhouette-alpha', 'silhouette-luma', 'alpha-add', 'luminescent-premul'];
let seed = 1;
const byte = () => (seed = (seed * 48271) % 2147483647) % 256;
const pixel = (i) => [byte(), byte(), byte(), [255, 128, 0, byte()][i % 4]];
const back = [], src = [];
for (let i = 0; i < 256; i++) { back.push(pixel(i)); src.push(pixel(i >> 2)); }
const out = modes.map(m => ({ mode: m, out: back.flatMap((b, i) => refPixel(m, b, src[i], 0, 0, 0).map(Math.round)) }));
process.stdout.write(JSON.stringify({ back: back.flat(), src: src.flat(), cases: out }));
