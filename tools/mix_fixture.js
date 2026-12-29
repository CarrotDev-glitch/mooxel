// Runs the editor's own retiming, gain and pan functions on test signals, and its ducking curve.
// node tools/mix_fixture.js ../kit/tests/golden/app-original.html > tests/golden/fixtures/mix.json
'use strict';
const html = require('fs').readFileSync(process.argv[2], 'utf8');

// The source of one top-level statement: from `start` until the braces balance on a line end.
function grab(start, after = 0) {
  const at = html.indexOf(start, after);
  if (at < 0) throw new Error('not found: ' + start);
  let end = at;
  for (;;) {
    end = html.indexOf('\n', end + 1);
    const text = html.slice(at, end);
    try { new Function(text); return text; } catch (e) { if (!(e instanceof SyntaxError)) throw e; }
  }
}
const window = {};
// Some names occur twice in the editor; these come from its audio script.
const audio = html.indexOf('<script id="mfAudio">');
const factory = grab('function MFDSPFactory(){');
const DSP = new Function(factory + '; return MFDSPFactory();')();
const rampAt = html.lastIndexOf('function rampFn', html.indexOf('function srcRange'));
const ramp = html.slice(rampAt, html.indexOf('function srcRange'));
const code = [
  'const rampCache = new Map(); const clamp = (x, a, b) => Math.max(a, Math.min(b, x));',
  'const rng = el => ({ has: true, in: 1, out: 2.5 });',
  ramp, grab('function srcRange('), grab('window._mfRemap = function'), grab('function srcTimeAudio('),
  grab('window._mfAudioRender = function'), grab('function srcAt(', audio), grab('function evalK(', audio), grab('function envAt(', audio),
  grab('function pan2(', audio), grab('function gainPan(', audio),
  'return { retime: window._mfAudioRender, gainPan };',
].join('\n');

let trackNow = { g: 0, pan: 0 };
const ed = new Function('window', 'DSP', 'dB', 'trkV', 'pctV', 'duckAt', code)(
  window, DSP, DSP.dB2lin, () => trackNow, v => v.volume, () => 1);

const SR = 48000, STRIDE = 197;
const tone = (f, a) => Float32Array.from({ length: 96000 }, (_, i) => a * Math.sin(2 * Math.PI * f * i / SR));
const source = [tone(220, .5), tone(330, .3)];
const buffer = chs => ({ sampleRate: SR, numberOfChannels: 2, length: chs[0].length,
  duration: chs[0].length / SR, getChannelData: c => chs[c] });
const ctx = { sampleRate: SR, createBuffer: (c, n) => buffer([new Float32Array(n), new Float32Array(n)]) };
const sample = chs => {
  const pick = a => { const o = []; for (let i = 0; i < a.length; i += STRIDE) o.push(+a[i].toFixed(7)); return o; };
  return { len: chs[0].length, left: pick(chs[0]), right: pick(chs[1]) };
};

const cases = [
  { name: 'plain' },
  { name: 'fades and volume', data: { vFadeIn: '0.4', vFadeOut: '0.6' }, volume: .6 },
  { name: 'volume line, pan line, track', settings: { g: -3, vk: [[0, -12], [1, 6]], pk: [[0, -1], [1.2, 1]] }, track: [-6, .5] },
  { name: 'static pan left', settings: { pan: -.7 } },
  { name: 'reverse keeps pitch', data: { vRev: '1', vOut: '1.8' } },
  { name: 'fast keeps pitch', data: { vSpeed: '2', vIn: '0.25' } },
  { name: 'slow, resampled', data: { vSpeed: '0.5', vPitch: '0', vRev: '1' } },
  { name: 'speed ramp', data: { vRamp: '[[0,0],[0.5,0.2],[1,1]]', vLoop: '0' } },
  { name: 'ramp with a line', data: { vRamp: '[[0,0],[0.4,0.7],[1,1]]', vPitch: '0' }, settings: { vk: [[0, 0], [2, -20]] } },
].map(c => {
  const data = c.data || {}, settings = c.settings || {}, volume = c.volume === undefined ? 1 : c.volume;
  const track = c.track || [0, 0];
  const el = { id: 'a' }, v = { dataset: data, volume, duration: 2, closest: () => el };
  const out = { name: c.name, data, settings, volume, track };
  const px = ed.retime(ctx, buffer(source), v, { in: 1, out: 2.5 });
  if (px) out.retimed = sample([px.getChannelData(0), px.getChannelData(1)]);
  trackNow = { g: track[0], pan: track[1] };
  const L = source[0].slice(0, 72000), R = source[1].slice(0, 72000);
  ed.gainPan(L, R, v, { in: 1, out: 2.5 }, DSP.normalize(settings), 'a', false, 1, SR);
  out.mixed = sample([L, R]);
  return out;
});
const active = Array.from({ length: 600 }, (_, i) => (i >= 100 && i < 180) || (i >= 250 && i < 251) || i >= 560 ? 1 : 0);
const cfg = { amt: 12, look: .15, hold: .4, atk: .08, rel: .6 };
console.log(JSON.stringify({ stride: STRIDE, cases,
  duck: { active, cfg, gain: Array.from(DSP.duckCurve(Uint8Array.from(active), 100, cfg), x => +x.toFixed(7)) } }));
