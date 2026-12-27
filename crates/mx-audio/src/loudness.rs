//! Loudness (ITU-R BS.1770-4 / EBU R128), true peak, the master limiter and the ducking curve.

use crate::dsp::{without_latency, Biquad, Coefs, Limiter};
use crate::settings::Duck;
use crate::{db_to_gain, gain_to_db, Stereo};
use std::f64::consts::PI;

fn k_weighting(fs: f64) -> [Coefs; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (PI * f0 / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = [
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (PI * f0 / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let high = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    [shelf, high]
}

/// Four times oversampled peak of one channel, linear.
pub fn true_peak(channel: &[f32]) -> f64 {
    const HALF: i64 = 6;
    let taps: Vec<Vec<f64>> = (0..4)
        .map(|p| {
            (-HALF + 1..=HALF)
                .map(|t| {
                    let x = t as f64 - f64::from(p) / 4.0;
                    let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) };
                    sinc * (0.5 + 0.5 * (PI * x / (HALF as f64 + 0.5)).cos())
                })
                .collect()
        })
        .collect();
    let n = channel.len() as i64;
    let mut peak = 0.0f64;
    for i in 0..n {
        let a = f64::from(channel[i as usize].abs());
        peak = peak.max(a);
        if a < peak * 0.5 && a < 0.25 {
            continue;
        }
        for phase in &taps[1..] {
            let s: f64 = phase
                .iter()
                .zip(i - HALF + 1..)
                .filter(|(_, j)| (0..n).contains(j))
                .map(|(h, j)| f64::from(channel[j as usize]) * h)
                .sum();
            peak = peak.max(s.abs());
        }
    }
    peak
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// LUFS. Minus infinity for silence.
    pub integrated: f64,
    pub momentary_max: f64,
    pub short_term_max: f64,
    pub range: f64,
    /// dBFS.
    pub sample_peak: f64,
}

pub fn measure(audio: &Stereo, fs: f64) -> Measure {
    let [shelf, high] = k_weighting(fs);
    let step = (fs * 0.1).round() as usize;
    let steps = audio.len() / step;
    // Mean square of each 100 ms, both channels added.
    let mut energy = vec![(0.0, 0.0); steps];
    for (c, channel) in [&audio.left, &audio.right].into_iter().enumerate() {
        let (mut a, mut b) = (Biquad::new(shelf), Biquad::new(high));
        for (j, chunk) in channel.chunks_exact(step).take(steps).enumerate() {
            let sum = chunk.iter().fold(0.0, |s, &x| {
                let v = b.process(a.process(f64::from(x)));
                s + v * v
            });
            if c == 0 {
                energy[j].0 = sum / step as f64;
            } else {
                energy[j].1 = sum / step as f64;
            }
        }
    }
    let lu = |z: f64| -0.691 + 10.0 * (z + 1e-20).log10();
    let blocks: Vec<f64> = energy
        .windows(4)
        .map(|w| w.iter().map(|e| e.0).chain(w.iter().map(|e| e.1)).sum::<f64>() / 4.0)
        .collect();
    let momentary_max = blocks.iter().map(|&z| lu(z)).fold(f64::NEG_INFINITY, f64::max);
    // Blocks above an absolute gate, then above a gate relative to their mean.
    let gated = |values: &[f64], below: f64| -> Vec<f64> {
        let abs: Vec<f64> = values.iter().copied().filter(|&z| lu(z) > -70.0).collect();
        if abs.is_empty() {
            return abs;
        }
        let gate = lu(abs.iter().sum::<f64>() / abs.len() as f64) - below;
        abs.into_iter().filter(|&z| lu(z) > gate).collect()
    };
    let kept = gated(&blocks, 10.0);
    let integrated = if kept.is_empty() {
        f64::NEG_INFINITY
    } else {
        lu(kept.iter().sum::<f64>() / kept.len() as f64)
    };
    let short: Vec<f64> = (0..)
        .step_by(10)
        .take_while(|j| j + 30 <= steps)
        .map(|j| energy[j..j + 30].iter().fold(0.0, |z, e| z + e.0 + e.1) / 30.0)
        .collect();
    let short_term_max = short.iter().map(|&z| lu(z)).fold(f64::NEG_INFINITY, f64::max);
    let mut spread: Vec<f64> = gated(&short, 20.0).into_iter().map(lu).collect();
    spread.sort_by(f64::total_cmp);
    let range = if spread.len() > 1 {
        let at = |q: f64| spread[(q * (spread.len() - 1) as f64).floor() as usize];
        at(0.95) - at(0.1)
    } else {
        0.0
    };
    let peak = audio.left.iter().chain(&audio.right).fold(0.0f32, |p, v| p.max(v.abs()));
    Measure {
        integrated,
        momentary_max,
        short_term_max,
        range,
        sample_peak: gain_to_db(f64::from(peak)),
    }
}

/// The offline brick-wall limiter on the whole mix.
pub fn limit(audio: &Stereo, fs: f64, ceil_db: f64, release_ms: f64) -> Stereo {
    let mut lim = Limiter::new(fs, ceil_db, 5.0, release_ms);
    let latency = lim.latency();
    without_latency(audio, latency, |l, r| lim.block(l, r))
}

/// RMS in dB, 100 values a second.
pub fn energy_envelope(channel: &[f32], fs: f64) -> Vec<f32> {
    let step = ((fs / 100.0).round() as usize).max(1);
    channel
        .chunks_exact(step)
        .map(|c| {
            let s: f64 = c.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
            (10.0 * (s / step as f64 + 1e-12).log10()) as f32
        })
        .collect()
}

/// From "is someone speaking" at `rate` values a second to the gain for music.
pub fn duck_curve(active: &[bool], rate: f64, cfg: &Duck) -> Vec<f32> {
    let n = active.len();
    let look = (cfg.look * rate).round() as usize;
    let hold = (cfg.hold * rate).round() as usize;
    let mut on = vec![false; n];
    let mut i = 0;
    while i < n {
        if active[i] {
            let from = i.saturating_sub(look);
            let to = (i + hold).min(n - 1);
            on[from..=to].fill(true);
            // As the editor: skip ahead over the held stretch.
            i = (i as i64).max(to as i64 - hold as i64) as usize;
        }
        i += 1;
    }
    let attack = (-1.0 / (cfg.atk * rate).max(1.0)).exp();
    let release = (-1.0 / (cfg.rel * rate).max(1.0)).exp();
    let mut g = 0.0;
    on.iter()
        .map(|&on| {
            let target = if on { -cfg.amt } else { 0.0 };
            let c = if target < g { attack } else { release };
            g = target + c * (g - target);
            db_to_gain(g) as f32
        })
        .collect()
}
