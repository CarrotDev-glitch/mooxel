const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const start = html.indexOf('// Plain JS reference of the same maths');
const code = html.slice(start, html.indexOf('// Self test:', start));
const { REF, REFO, REFV, refPixel } = new Function(code + 'return { REF, REFO, REFV, refPixel };')();
const std = {
  normal: (b, s) => s, multiply: (b, s) => b * s, screen: (b, s) => b + s - b * s,
  darken: Math.min, lighten: Math.max, difference: (b, s) => Math.abs(b - s),
  exclusion: (b, s) => b + s - 2 * b * s,
  'hard-light': (b, s) => s <= .5 ? 2 * b * s : 1 - 2 * (1 - b) * (1 - s),
  overlay: (b, s) => b <= .5 ? 2 * b * s : 1 - 2 * (1 - b) * (1 - s)
};
Object.assign(REF, std);
// Modes the editor leaves to the browser: formulas from the W3C Compositing and Blending spec.
const css = {
  'color-dodge': (b, s) => b === 0 ? 0 : s >= 1 ? 1 : Math.min(1, b / (1 - s)),
  'color-burn': (b, s) => b >= 1 ? 1 : s <= 0 ? 0 : 1 - Math.min(1, (1 - b) / s),
  'soft-light': (b, s) => {
    if (s <= .5) return b - (1 - 2 * s) * b * (1 - b);
    const d = b <= .25 ? ((16 * b - 12) * b + 4) * b : Math.sqrt(b);
    return b + (2 * s - 1) * (d - b);
  }
};
Object.assign(REF, css);
const lum = c => .3 * c[0] + .59 * c[1] + .11 * c[2];
const clip = c => {
  const l = lum(c), n = Math.min(...c), x = Math.max(...c);
  if (n < 0) c = c.map(v => l + (v - l) * l / (l - n));
  if (x > 1) c = c.map(v => l + (v - l) * (1 - l) / (x - l));
  return c;
};
const setLum = (c, l) => { const d = l - lum(c); return clip(c.map(v => v + d)); };
const sat = c => Math.max(...c) - Math.min(...c);
const setSat = (c, s) => { const n = Math.min(...c), r = sat(c); return c.map(v => r > 0 ? (v - n) * s / r : 0); };
Object.assign(REFV, {
  hue: (b, s) => setLum(setSat(s, sat(b)), lum(b)),
  saturation: (b, s) => setLum(setSat(b, sat(s)), lum(b)),
  color: (b, s) => setLum(s, lum(b)),
  luminosity: (b, s) => setLum(b, lum(s))
});
// The editor maps add and linear dodge to CSS plus-lighter: premultiplied addition.
REFO.add = REFO['linear-dodge'] = (B, S) => {
  const ab = B[3] / 255, as = S[3] / 255, a = Math.min(1, ab + as);
  return [0, 1, 2].map(i => Math.min(B[i] * ab + S[i] * as, 255 * a)).concat([255 * a]);
};
const modes = [...Object.keys(std), 'linear-burn', 'classic-color-burn', 'classic-color-dodge', 'subtract', 'divide',
  'classic-difference', 'linear-light', 'vivid-light', 'pin-light', 'hard-mix', 'darker-color', 'lighter-color',
  'stencil-alpha', 'stencil-luma', 'silhouette-alpha', 'silhouette-luma', 'alpha-add', 'luminescent-premul',
  ...Object.keys(css), 'add', 'linear-dodge', 'hue', 'saturation', 'color', 'luminosity', 'dissolve', 'dancing-dissolve'];
const SEED = 7; // frame seed for dancing dissolve
let seed = 1;
const byte = () => (seed = (seed * 48271) % 2147483647) % 256;
const pixel = (i) => [byte(), byte(), byte(), [255, 128, 0, byte()][i % 4]];
const back = [], src = [];
for (let i = 0; i < 256; i++) { back.push(pixel(i)); src.push(pixel(i >> 2)); }
const out = modes.map(m => ({ mode: m, out: back.flatMap((b, i) => refPixel(m, b, src[i], i % 32, Math.floor(i / 32), SEED).map(Math.round)) }));
process.stdout.write(JSON.stringify({ seed: SEED, back: back.flat(), src: src.flat(), cases: out }));
