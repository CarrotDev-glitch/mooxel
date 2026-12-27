//! The editor's clip chain: de-hum, denoise, gate, EQ, compressor, limiter. A translation of its `MFDSP` script.

use crate::settings::{self, BandKind};
use crate::{db_to_gain, gain_to_db, Stereo};
use std::f64::consts::TAU;

/// Coefficients `[b0, b1, b2, a1, a2]`, normalised by `a0`.
pub type Coefs = [f64; 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Band(BandKind),
    Notch,
}

/// RBJ cookbook filters.
pub fn coefs(filter: Filter, fs: f64, f: f64, q: f64, gain_db: f64) -> Coefs {
    let f = f.max(10.0).min(fs * 0.49);
    let q = q.max(0.05);
    let w = TAU * f / fs;
    let (cs, sn) = (w.cos(), w.sin());
    let a = 10f64.powf(gain_db / 40.0);
    let al = sn / (2.0 * q);
    let s = 2.0 * a.sqrt() * al;
    let [b0, b1, b2, a0, a1, a2] = match filter {
        Filter::Band(BandKind::Bell) => [1.0 + al * a, -2.0 * cs, 1.0 - al * a, 1.0 + al / a, -2.0 * cs, 1.0 - al / a],
        Filter::Band(BandKind::LowShelf) => [
            a * ((a + 1.0) - (a - 1.0) * cs + s),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
            a * ((a + 1.0) - (a - 1.0) * cs - s),
            (a + 1.0) + (a - 1.0) * cs + s,
            -2.0 * ((a - 1.0) + (a + 1.0) * cs),
            (a + 1.0) + (a - 1.0) * cs - s,
        ],
        Filter::Band(BandKind::HighShelf) => [
            a * ((a + 1.0) + (a - 1.0) * cs + s),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
            a * ((a + 1.0) + (a - 1.0) * cs - s),
            (a + 1.0) - (a - 1.0) * cs + s,
            2.0 * ((a - 1.0) - (a + 1.0) * cs),
            (a + 1.0) - (a - 1.0) * cs - s,
        ],
        Filter::Band(BandKind::HighPass) => [(1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al],
        Filter::Band(BandKind::LowPass) => [(1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al],
        Filter::Notch => [1.0, -2.0 * cs, 1.0, 1.0 + al, -2.0 * cs, 1.0 - al],
    };
    [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
}

/// Transposed direct form II.
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    c: Coefs,
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn new(c: Coefs) -> Self {
        Self { c, z1: 0.0, z2: 0.0 }
    }

    pub fn process(&mut self, x: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.c;
        let y = b0 * x + self.z1;
        self.z1 = b1 * x - a1 * y + self.z2;
        self.z2 = b2 * x - a2 * y;
        y
    }
}

/// One filter per channel.
struct Pair(Biquad, Biquad);

impl Pair {
    fn new(c: Coefs) -> Self {
        Self(Biquad::new(c), Biquad::new(c))
    }

    fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (l, r) in l.iter_mut().zip(r) {
            *l = self.0.process(f64::from(*l)) as f32;
            *r = self.1.process(f64::from(*r)) as f32;
        }
    }
}

struct Gate {
    thr: f64,
    close: f64,
    floor: f64,
    attack: f64,
    release: f64,
    hold: u64,
    decay: f64,
    env: f64,
    gain: f64,
    held: u64,
    open: bool,
}

impl Gate {
    fn new(s: &settings::Gate, fs: f64) -> Self {
        Self {
            thr: db_to_gain(s.thr),
            close: db_to_gain(s.thr - 3.0),
            floor: db_to_gain(s.rng),
            attack: 1.0 - (-1.0 / (s.atk.max(0.1) * 0.001 * fs)).exp(),
            release: 1.0 - (-1.0 / (s.rel.max(1.0) * 0.001 * fs)).exp(),
            hold: (s.hold * 0.001 * fs + 0.5).floor() as u64,
            decay: (-1.0 / (0.02 * fs)).exp(),
            env: 0.0,
            gain: 1.0,
            held: 0,
            open: false,
        }
    }

    fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (l, r) in l.iter_mut().zip(r) {
            let a = f64::from(l.abs().max(r.abs()));
            self.env = if a > self.env { a } else { self.env * self.decay };
            if !self.open {
                if self.env > self.thr {
                    self.open = true;
                    self.held = self.hold;
                }
            } else if self.env < self.close {
                if self.held > 0 {
                    self.held -= 1;
                } else {
                    self.open = false;
                }
            } else {
                self.held = self.hold;
            }
            let target = if self.open { 1.0 } else { self.floor };
            let k = if target > self.gain { self.attack } else { self.release };
            self.gain += (target - self.gain) * k;
            *l = (f64::from(*l) * self.gain) as f32;
            *r = (f64::from(*r) * self.gain) as f32;
        }
    }
}

struct Comp {
    s: settings::Comp,
    makeup: f64,
    attack: f64,
    release: f64,
    reduction_db: f64,
}

impl Comp {
    fn new(s: &settings::Comp, fs: f64) -> Self {
        Self {
            s: *s,
            makeup: db_to_gain(s.mk),
            attack: (-1.0 / (s.atk.max(0.05) * 0.001 * fs)).exp(),
            release: (-1.0 / (s.rel.max(1.0) * 0.001 * fs)).exp(),
            reduction_db: 0.0,
        }
    }

    fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        let knee = self.s.knee;
        let slope = 1.0 / self.s.ratio.max(1.0) - 1.0;
        let mix = self.s.mix;
        for (l, r) in l.iter_mut().zip(r) {
            let over = gain_to_db(f64::from(l.abs().max(r.abs()))) - self.s.thr;
            let gr = if knee < 0.01 {
                if over > 0.0 {
                    slope * over
                } else {
                    0.0
                }
            } else if 2.0 * over < -knee {
                0.0
            } else if 2.0 * over.abs() <= knee {
                let x = over + knee / 2.0;
                slope * x * x / (2.0 * knee)
            } else {
                slope * over
            };
            let c = if gr < self.reduction_db { self.attack } else { self.release };
            self.reduction_db = gr + c * (self.reduction_db - gr);
            let m = db_to_gain(self.reduction_db) * self.makeup;
            let d = 1.0 - mix;
            for v in [l, r] {
                let x = f64::from(*v);
                *v = (x * d + x * m * mix) as f32;
            }
        }
    }
}

/// Look-ahead limiter: the sliding minimum of the needed gain, averaged over the window. Delays by `len - 1`.
pub(crate) struct Limiter {
    len: usize,
    delay: Vec<[f32; 2]>,
    at: usize,
    queue: Vec<(f32, u64)>,
    head: usize,
    tail: usize,
    n: u64,
    window: Vec<f32>,
    sum: f64,
    window_at: usize,
    gain: f64,
    ceil: f64,
    release: f64,
}

impl Limiter {
    pub(crate) fn new(fs: f64, ceil_db: f64, look_ms: f64, release_ms: f64) -> Self {
        let len = ((look_ms * 0.001 * fs + 0.5).floor() as usize).max(2);
        Self {
            len,
            delay: vec![[0.0; 2]; len - 1],
            at: 0,
            queue: vec![(0.0, 0); len + 1],
            head: 0,
            tail: 0,
            n: 0,
            window: vec![1.0; len],
            sum: len as f64,
            window_at: 0,
            gain: 1.0,
            ceil: db_to_gain(ceil_db),
            release: (-1.0 / (release_ms.max(5.0) * 0.001 * fs)).exp(),
        }
    }

    pub(crate) fn latency(&self) -> usize {
        self.len - 1
    }

    pub(crate) fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        let cap = self.len + 1;
        for (l, r) in l.iter_mut().zip(r) {
            let p = f64::from(l.abs().max(r.abs()));
            let g = if p > self.ceil { self.ceil / p } else { 1.0 };
            let n = self.n;
            self.n += 1;
            while self.tail > self.head && f64::from(self.queue[(self.tail - 1) % cap].0) >= g {
                self.tail -= 1;
            }
            self.queue[self.tail % cap] = (g as f32, n);
            self.tail += 1;
            while self.queue[self.head % cap].1 + self.len as u64 <= n {
                self.head += 1;
            }
            let m = self.queue[self.head % cap].0;
            self.sum += f64::from(m) - f64::from(self.window[self.window_at]);
            self.window[self.window_at] = m;
            self.window_at = (self.window_at + 1) % self.len;
            let s = self.sum / self.len as f64;
            self.gain = if s < self.gain { s } else { s + self.release * (self.gain - s) };
            let held = self.delay[self.at];
            self.delay[self.at] = [*l, *r];
            self.at = (self.at + 1) % self.delay.len();
            *l = (f64::from(held[0]) * self.gain) as f32;
            *r = (f64::from(held[1]) * self.gain) as f32;
        }
    }
}

struct Fft {
    rev: Vec<usize>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        Self {
            rev: (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect(),
            cos: (0..n / 2).map(|k| (TAU * k as f64 / n as f64).cos()).collect(),
            sin: (0..n / 2).map(|k| -(TAU * k as f64 / n as f64).sin()).collect(),
        }
    }

    fn run(&self, re: &mut [f64], im: &mut [f64], inverse: bool) {
        let n = self.rev.len();
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= n {
            let (half, step) = (size / 2, n / size);
            for i in (0..n).step_by(size) {
                for j in 0..half {
                    let (wr, wi) = (self.cos[j * step], if inverse { -self.sin[j * step] } else { self.sin[j * step] });
                    let (a, b) = (i + j, i + j + half);
                    let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            size <<= 1;
        }
        if inverse {
            let s = 1.0 / n as f64;
            re.iter_mut().chain(im.iter_mut()).for_each(|v| *v *= s);
        }
    }
}

const NFFT: usize = 1024;
const HOP: usize = 256;
const BINS: usize = NFFT / 2 + 1;
const BANDS: usize = 48;

fn window() -> Vec<f64> {
    (0..NFFT)
        .map(|i| (0.5 - 0.5 * (TAU * i as f64 / NFFT as f64).cos()).sqrt())
        .collect()
}

fn band_edges(fs: f64) -> Vec<f64> {
    let (lo, hi) = (50.0, fs / 2.0);
    (0..=BANDS).map(|i| lo * f64::powf(hi / lo, i as f64 / BANDS as f64)).collect()
}

/// 48 band levels in dB to power per FFT bin.
fn profile_bins(profile: &[f64], fs: f64) -> Vec<f64> {
    let e = band_edges(fs);
    let centre: Vec<f64> = (0..BANDS).map(|i| (e[i] * e[i + 1]).sqrt()).collect();
    (0..BINS)
        .map(|k| {
            let f = (k as f64 * fs / NFFT as f64).max(1.0);
            let db = if f <= centre[0] {
                profile[0]
            } else if f >= centre[BANDS - 1] {
                profile[BANDS - 1]
            } else {
                let mut i = 0;
                while i < BANDS - 2 && f > centre[i + 1] {
                    i += 1;
                }
                let u = (f.ln() - centre[i].ln()) / (centre[i + 1].ln() - centre[i].ln());
                profile[i] + (profile[i + 1] - profile[i]) * u
            };
            10f64.powf(db / 10.0)
        })
        .collect()
}

/// The noise profile of a stretch that holds noise only. `None` if it is shorter than one FFT window.
pub fn learn_profile(samples: &[f32], fs: f64) -> Option<Vec<f64>> {
    let (fft, w) = (Fft::new(NFFT), window());
    let mut sum = vec![0.0; BINS];
    let mut frames = 0;
    let mut start = 0;
    while start + NFFT <= samples.len() {
        let mut re: Vec<f64> = (0..NFFT).map(|i| f64::from(samples[start + i]) * w[i]).collect();
        let mut im = vec![0.0; NFFT];
        fft.run(&mut re, &mut im, false);
        for k in 0..BINS {
            sum[k] += re[k] * re[k] + im[k] * im[k];
        }
        frames += 1;
        start += HOP;
    }
    if frames == 0 {
        return None;
    }
    let e = band_edges(fs);
    let bin = |f: f64| f * NFFT as f64 / fs;
    Some(
        (0..BANDS)
            .map(|b| {
                let k0 = bin(e[b]).floor().max(0.0) as usize;
                let k1 = (bin(e[b + 1]).ceil() as usize).min(BINS).max(k0 + 1);
                let s: f64 = sum[k0..k1].iter().map(|v| v / f64::from(frames)).sum();
                (10.0 * (s / (k1 - k0) as f64 + 1e-20).log10()).clamp(-140.0, 20.0)
            })
            .collect(),
    )
}

/// Spectral subtraction. Delays by [`NFFT`].
struct Denoiser {
    fft: Fft,
    window: Vec<f64>,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    at: usize,
    count: usize,
    smooth: Vec<f64>,
    current: Vec<f64>,
    history: Vec<Vec<f64>>,
    history_at: usize,
    frames: usize,
    warm: bool,
    gain: Vec<f64>,
    fixed: Option<Vec<f64>>,
    floor: f64,
    strength: f64,
}

impl Denoiser {
    fn new(s: &settings::Denoise, fs: f64) -> Self {
        let buffers = || [vec![0.0; NFFT], vec![0.0; NFFT]];
        Self {
            fft: Fft::new(NFFT),
            window: window(),
            input: buffers(),
            output: buffers(),
            at: 0,
            count: 0,
            smooth: vec![0.0; BINS],
            current: vec![1e30; BINS],
            history: vec![vec![1e30; BINS]; 8],
            history_at: 0,
            frames: 0,
            warm: false,
            gain: vec![1.0; BINS],
            fixed: s.prof.as_ref().map(|p| profile_bins(p, fs)),
            floor: db_to_gain(-s.amt),
            strength: 1.0 + 3.0 * s.sens,
        }
    }

    fn block(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (l, r) in l.iter_mut().zip(r) {
            let i = self.at;
            for (c, v) in [l, r].into_iter().enumerate() {
                self.input[c][i] = *v;
                *v = self.output[c][i];
                self.output[c][i] = 0.0;
            }
            self.at = (i + 1) % NFFT;
            self.count += 1;
            if self.count == HOP {
                self.count = 0;
                self.frame();
            }
        }
    }

    /// Both channels go through one complex FFT, left as the real part and right as the imaginary.
    fn frame(&mut self) {
        let start = self.at;
        let take =
            |channel: &Vec<f32>| -> Vec<f64> { (0..NFFT).map(|n| f64::from(channel[(start + n) % NFFT]) * self.window[n]).collect() };
        let (mut re, mut im) = (take(&self.input[0]), take(&self.input[1]));
        self.fft.run(&mut re, &mut im, false);
        let mut power = vec![0.0; BINS];
        for k in 0..BINS {
            let m = (NFFT - k) % NFFT;
            power[k] = (re[k] * re[k] + im[k] * im[k] + re[m] * re[m] + im[m] * im[m]) * 0.25;
            self.smooth[k] = if self.warm {
                0.85 * self.smooth[k] + 0.15 * power[k]
            } else {
                power[k]
            };
            if self.smooth[k] < self.current[k] {
                self.current[k] = self.smooth[k];
            }
        }
        self.warm = true;
        self.frames += 1;
        if self.frames == 12 {
            self.frames = 0;
            self.history[self.history_at].copy_from_slice(&self.current);
            self.history_at = (self.history_at + 1) % 8;
            self.current.copy_from_slice(&self.smooth);
        }
        let floor2 = self.floor * self.floor;
        let raw: Vec<f64> = (0..BINS)
            .map(|k| {
                let noise = match &self.fixed {
                    Some(fixed) => fixed[k],
                    None => self.history.iter().fold(self.current[k], |m, h| m.min(h[k])) * 1.8,
                };
                let g2 = 1.0 - self.strength * noise / (power[k] + 1e-20);
                if g2 > floor2 {
                    g2.sqrt()
                } else {
                    self.floor
                }
            })
            .collect();
        for k in 0..BINS {
            let g = 0.25 * raw[k.saturating_sub(1)] + 0.5 * raw[k] + 0.25 * raw[(k + 1).min(BINS - 1)];
            self.gain[k] = if g > self.gain[k] { g } else { 0.7 * self.gain[k] + 0.3 * g };
        }
        for k in 0..BINS {
            let g = self.gain[k];
            re[k] *= g;
            im[k] *= g;
            if k > 0 && k < NFFT / 2 {
                re[NFFT - k] *= g;
                im[NFFT - k] *= g;
            }
        }
        self.fft.run(&mut re, &mut im, true);
        for n in 0..NFFT {
            let p = (start + n) % NFFT;
            let w = self.window[n] * 0.5;
            self.output[0][p] = (f64::from(self.output[0][p]) + re[n] * w) as f32;
            self.output[1][p] = (f64::from(self.output[1][p]) + im[n] * w) as f32;
        }
    }
}

/// One clip's effects, block by block. Build a new one when the settings change.
pub struct Chain {
    hum: Vec<Pair>,
    denoise: Option<Denoiser>,
    gate: Option<Gate>,
    eq: Vec<Pair>,
    comp: Option<Comp>,
    limiter: Option<Limiter>,
}

impl Chain {
    pub fn new(s: &settings::Clip, fs: f64) -> Self {
        let on = s.on;
        let hum = (1..=if on && s.hum.on { s.hum.n } else { 0 })
            .map(|i| {
                let f = s.hum.f * i as f64;
                Pair::new(if f > fs * 0.45 {
                    [1.0, 0.0, 0.0, 0.0, 0.0]
                } else {
                    coefs(Filter::Notch, fs, f, s.hum.q, 0.0)
                })
            })
            .collect();
        let eq = s
            .bands
            .iter()
            .filter(|_| on && s.eq_on)
            .filter(|b| b.on && (matches!(b.kind, BandKind::HighPass | BandKind::LowPass) || b.g.abs() > 0.01))
            .map(|b| Pair::new(coefs(Filter::Band(b.kind), fs, b.f, b.q, b.g)))
            .collect();
        Self {
            hum,
            denoise: (on && s.denoise.on).then(|| Denoiser::new(&s.denoise, fs)),
            gate: (on && s.gate.on).then(|| Gate::new(&s.gate, fs)),
            eq,
            comp: (on && s.comp.on).then(|| Comp::new(&s.comp, fs)),
            limiter: (on && s.limiter.on).then(|| Limiter::new(fs, s.limiter.ceil, 2.0, s.limiter.rel)),
        }
    }

    /// Delay in samples.
    pub fn latency(&self) -> usize {
        self.denoise.as_ref().map_or(0, |_| NFFT) + self.limiter.as_ref().map_or(0, Limiter::latency)
    }

    /// In place. The channels must be the same length.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        self.hum.iter_mut().for_each(|f| f.block(l, r));
        if let Some(d) = &mut self.denoise {
            d.block(l, r);
        }
        if let Some(g) = &mut self.gate {
            g.block(l, r);
        }
        self.eq.iter_mut().for_each(|f| f.block(l, r));
        if let Some(c) = &mut self.comp {
            c.block(l, r);
        }
        if let Some(lim) = &mut self.limiter {
            lim.block(l, r);
        }
    }
}

/// Runs a whole buffer through `run` and removes the delay, so the output lines up with the input.
pub(crate) fn without_latency(input: &Stereo, latency: usize, mut run: impl FnMut(&mut [f32], &mut [f32])) -> Stereo {
    let n = input.len();
    let mut out = input.clone();
    out.left.truncate(n);
    out.right.truncate(n);
    out.left.resize(n + latency, 0.0);
    out.right.resize(n + latency, 0.0);
    for (l, r) in out.left.chunks_mut(4096).zip(out.right.chunks_mut(4096)) {
        run(l, r);
    }
    out.left.drain(..latency);
    out.right.drain(..latency);
    out
}

/// A whole clip through its effects, same length out.
pub fn process(input: &Stereo, s: &settings::Clip, fs: f64) -> Stereo {
    let mut chain = Chain::new(s, fs);
    let latency = chain.latency();
    without_latency(input, latency, |l, r| chain.process(l, r))
}
