// Usage: node tools/transition_fixture.js app-original.html > tests/golden/fixtures/transitions.json
// Runs the editor's own transition functions and writes their CSS without units.
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const part = (from, to, after = 0) => {
  const a = html.indexOf(from, after), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('not found: ' + from);
  return html.slice(a, b);
};
const builtin = part('const EO = p =>', 'window._mfTR = TR;');
const catalogue = part('const R = Math.PI/180, sn', 'const META = {};', html.indexOf('(function trnBoot('));
const wrapper = 'CAT.forEach(c => { if(c[4]){ const fn = c[4]; TR[c[0]] = (p,s,P) => { if(p >= .995) return {}; const Q = Object.assign({}, D0, P), g = Q.a*R; return fn(p, s, Q, 1 - p, [cs(g), sn(g)]); }; } });';
const { TR, CAT } = new Function(builtin + catalogue + wrapper + 'return { TR, CAT };')();

const canon = (key, text) => {
  let s = String(text).replace(/(\d)(px|deg|%)/g, '$1').replace(/#000/g, 'K').replace(/transparent/g, 'T');
  if (key === 'm') s = s.replace(/([KT]) ([-\d.e+]+) ([-\d.e+]+)/g, '$1 $2,$1 $3');
  if (key === 'c' && s.startsWith('inset(')) {
    const [sides, round] = s.slice(6, -1).split(' round ');
    let v = sides.split(' ');
    if (v.length === 1) v = [v[0], v[0], v[0], v[0]];
    s = 'inset(' + v.join(' ') + (round !== undefined && +round !== 0 ? ' round ' + round : '') + ')';
  }
  return s;
};
const other = { a: 45, i: 1, s: 1, n: 5 };
const cases = [];
for (const c of CAT) {
  const id = c[0];
  for (const params of c[3] ? [{}, other] : [{}])
    for (const side of [1, -1])
      for (const p of [0, 0.1, 0.37, 0.5, 0.73, 0.93, 0.999]) {
        const q = TR[id](p, side, params) || {};
        const css = {};
        for (const k of Object.keys(q)) css[k] = canon(k, q[k]);
        cases.push({ id, side, p, params, css });
      }
}
process.stdout.write(JSON.stringify({ ids: CAT.map(c => c[0]), cases }));
