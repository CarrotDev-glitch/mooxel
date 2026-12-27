// Usage: node tools/grade_fixture.js app-original.html > tests/golden/fixtures/grade.json
// Runs the editor's own grade builder, its CPU copy of the shader, and its built-in looks.
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const part = (from, to, after = 0) => {
  const a = html.indexOf(from, after), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('not found: ' + from);
  return html.slice(a, b);
};
const cm = part('const CM = (function(){', 'const CDLDEF = CM.CDLDEF;');
const model = part('const WDEF = () =>', 'const NUMK =', html.indexOf(cm));
const looks = part('const ang = (deg, s, m)', '/* ================================================================ DOM */', html.indexOf('/* ---- built-in looks'));
const { CM, DEF, LOOKS } = new Function(cm + 'const CDLDEF = CM.CDLDEF;' + model + looks + 'return { CM, DEF, LOOKS };')();

const inputs = [[0, 0, 0], [1, 1, 1], [0.18, 0.18, 0.18], [0.5, 0.5, 0.5], [0.8, 0.2, 0.1], [0.1, 0.7, 0.3], [0.2, 0.3, 0.9], [0.95, 0.9, 0.05]];
const wheel = [0.3, -0.2, 0.1];
const settings = [
  [{}, {}], [{ exp: 1 }, {}], [{ exp: -1.5, temp: 0.5, tint: -0.3 }, {}], [{ temp: -0.7, tint: 0.6 }, { cat: 'cat16' }],
  [{ lift: wheel, gamma: [-0.2, 0.3, 0.2], gain: [0.1, 0.4, -0.1], off: [0.2, 0.1, 0.05], lm: 0.5 }, {}],
  [{ con: 0.4, pv: 0.5, sat: 0.3, vib: -0.4 }, {}], [{ sh: 0.6, hl: -0.5, hue: 40 }, {}],
  [{ pm: 1, cdl: { s: [1.2, 0.9, 1], o: [0.02, -0.03, 0], p: [0.9, 1.1, 1], sat: 1.3 } }, {}],
  [{ exp: 2 }, { tm: 1, tmk: 0.6, gm: 1 }], [{ exp: 0.3 }, { ws: 'acescct', out: 'srgb' }],
  [{ con: 0.2, gain: wheel }, { ws: 'display' }], [{ cs: 'slog3' }, {}], [{ cs: 'logc4', exp: 0.5 }, { tm: 1, gm: 1 }],
  [{ cs: 'bmdfilm5' }, { out: 'srgb' }], [{}, { dcs: 'vlog' }], [{ cs: 'slog3', bp: { cm: 1 } }, {}],
  [{ exp: 1, con: 0.5, bp: { pri: 1 } }, {}], [{ mix: 0.4, xs: 0.4, xh: 0.5, exp: 0.2 }, {}],
  ...LOOKS.map(l => [l[2], {}])
];
const cases = settings.map(([g, tl]) => {
  const P = CM.build(Object.assign(DEF(), g), Object.assign({}, tl), null);
  const U = {};
  for (const [k, v] of Object.entries(P.U)) U[k] = [].concat(v);
  const flat = !P.U.uF[0] && !P.U.uF[1];
  return { grade: g, timeline: tl, uniforms: U, identity: P.meta.identity,
    out: flat ? inputs.map(c => CM.cpuApply(P, c)) : null };
});
process.stdout.write(JSON.stringify({ inputs, looks: LOOKS.map(l => ({ name: l[0], grade: l[2] })), cases }));
