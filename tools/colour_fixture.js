// Usage: node tools/colour_fixture.js app-original.html > tests/golden/fixtures/colour-pipeline.json
// Runs the editor's own colour-space, curve and LUT code.
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const cm = html.indexOf('const CM = (function(){');
const part = (from, to) => {
  const a = html.indexOf(from, cm), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('not found: ' + from);
  return html.slice(a, b);
};
const code = part('const clamp =', 'white balance: Kelvin').replace(/\/\*[^*]*$/, '')
  + 'const curveDefault = k => k === "m" ? [[0,0],[1,1]] : [[0,.5],[1,.5]];\n'
  + part('function curveFn(', 'const cvOn =')
  + part('const CN = 1024', '/* ================================================================ LUTs')
  + part('function hashStr(', 'function addLut(')
  + part('function parseCube(', '/* persistence');
const E = new Function(code + 'return { PRIM, CURVE, CS, conv, lumaOf, curveFn, buildCurveTex, parseCube };')();

const spaces = E.CS.filter(c => c.curve).map(c => {
  const curve = E.CURVE.find(k => k.id === c.curve);
  const codes = [-0.05, 0, 0.004, 0.02, 0.0925, 0.125, 0.18, 0.25, 0.4, 0.5, 0.65, 0.75, 0.9, 1, 1.1];
  const linear = [-0.01, 0, 0.001, 0.0026, 0.008, 0.01, 0.011, 0.05, 0.18, 0.5, 1, 4, 16, 50];
  return {
    id: c.id, curve: c.curve, primaries: c.prim,
    decode: codes.map(x => [x, curve.dec(x)]), encode: linear.map(y => [y, curve.enc(y)])
  };
});
const matrices = [];
for (const from of Object.keys(E.PRIM))
  for (const to of ['rec709', 'dwg', 'ap1'])
    for (const cat of ['bradford', 'cat16'])
      matrices.push({ from, to, cat, m: E.conv(E.PRIM[from], E.PRIM[to], cat) });

const curves = [
  { periodic: false, points: [[0, 0], [1, 1]] },
  { periodic: false, points: [[0, 0], [0.25, 0.15], [0.75, 0.88], [1, 1]] },
  { periodic: false, points: [[0.1, 0.05], [0.3, 0.6], [0.35, 0.6], [0.6, 0.2], [0.9, 0.95]] },
  { periodic: false, points: [[0, 0], [0.45, 0.05], [0.55, 0.95], [1, 1]] },
  { periodic: false, points: [[0.5, 0.7]] },
  { periodic: true, points: [[0, 0.5], [0.33, 0.8], [0.66, 0.3]] }
].map(c => {
  const f = E.curveFn(c.points, c.periodic);
  return { ...c, out: Array.from({ length: 67 }, (_, i) => f(i / 60 - 0.05)) };
});

const rows = { m: [[0, 0], [0.5, 0.6], [1, 1]], r: [[0, 0.1], [1, 0.9]], g: [[0, 0], [1, 1]], b: [[0, 0], [0.3, 0.2], [1, 1]],
  hh: [[0, 0.5], [0.3, 0.7], [0.7, 0.4]], hs: [[0, 0.5], [0.5, 0.9]], ls: [[0, 0.3], [1, 0.6]] };
const table = E.buildCurveTex({ cv: rows });
const texture = { curves: rows, samples: [] };
for (let row = 0; row < 4; row++)
  for (const i of [0, 1, 100, 307, 512, 700, 1022, 1023])
    texture.samples.push({ row, i, rgba: Array.from(table.slice((row * 1024 + i) * 4, (row * 1024 + i) * 4 + 4)) });

const cube3 = ['TITLE "Test"', '# comment', 'LUT_3D_SIZE 2', 'DOMAIN_MIN 0 0 0', 'DOMAIN_MAX 1 1 2'];
for (let i = 0; i < 8; i++) cube3.push(`${(i & 1) * 0.9} ${((i >> 1) & 1) * 0.8} ${(i >> 2) * 0.7}`);
const files = [cube3.join('\r\n'), 'LUT_1D_SIZE 3\n0 0 0\n0.5 0.4 0.3 # mid\n1 1 1\n'];
const luts = files.map(text => {
  const l = E.parseCube(text, 'file');
  return { text, name: l.name, kind: l.kind, n: l.n, dmin: l.dmin, dmax: l.dmax, w: l.w, h: l.h, rgba: Array.from(l.rgba) };
});
const bad = ['', 'LUT_3D_SIZE 2\n0 0 0\n', 'LUT_1D_SIZE 2\nLUT_3D_SIZE 2\n', 'LUT_1D_SIZE 2\n0 0 x\n1 1 1\n',
  'LUT_1D_SIZE 2\nDOMAIN_MIN 1 0 0\n0 0 0\n1 1 1\n', 'LUT_3D_SIZE 130\n'];
for (const text of bad) {
  let threw = false;
  try { E.parseCube(text, 'bad'); } catch (_) { threw = true; }
  if (!threw) throw new Error('editor accepted: ' + text);
}
process.stdout.write(JSON.stringify({ spaces, matrices, curves, texture, luts, bad }));
