// Usage: node tools/easing_fixture.js app-original.html > tests/golden/fixtures/easing-engine.json
// Samples every named easing of the editor's keyframe engine.
const fs = require('fs');
const html = fs.readFileSync(process.argv[2], 'utf8');
const part = (from, to) => {
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error('not found: ' + from);
  return html.slice(a, b);
};
const code = part('const FAM={sine:', 'const cap=s=>') + part('function bez(p,u){', 'const segVal=');
const { ORDER, shape } = new Function(code + 'return { ORDER, shape };')();
const out = {};
for (const ease of ORDER) out[ease] = Array.from({ length: 41 }, (_, i) => shape({ ease, interp: ease === 'step' ? 'step' : undefined }, i / 40));
out.custom = Array.from({ length: 41 }, (_, i) => shape({ ease: 'custom', bez: [0.34, 1.3, 0.64, 1] }, i / 40));
process.stdout.write(JSON.stringify(out));
