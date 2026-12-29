//! The mixdown, as the editor exports it: each clip is retimed, run through its effects, given gain and pan, and
//! summed, then the master gain and limiter apply. Playback uses the same mix.

use crate::loudness::{self, Measure};
use crate::settings::{self, Mixer, Role};
use crate::{db_to_gain, dsp, gain_to_db, Stereo, RATE};
use mx_model::{Format, Layer, LayerId, Project};
use mx_render::scene::{clips, source_time, Clip as Range};
use serde_json::Value;
use std::f64::consts::{PI, TAU};

/// Longest mix, in seconds.
const MAX_SECONDS: f64 = 2.0 * 3600.0;

/// Decoded audio of a media layer at [`RATE`]. `None` if it has none.
pub trait AudioSource {
    fn audio(&self, layer: &LayerId) -> Result<Option<&Stereo>, String>;
}

/// One audible clip.
struct Voice<'a> {
    data: &'a Value,
    /// `data` without `vFreeze`: a frozen picture does not freeze the sound in the editor.
    timing: Value,
    range: Range,
    settings: settings::Clip,
    source: &'a Stereo,
    /// `vVol`, 0 to 1.
    volume: f64,
    track: (f64, f64),
}

fn number(data: &Value, key: &str) -> Option<f64> {
    let v = &data[key];
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|v| v.is_finite())
}

fn flag(data: &Value, key: &str, value: &str) -> bool {
    data[key].as_str() == Some(value)
}

impl Voice<'_> {
    /// Where the source is read for timeline time `t`, when `length` seconds of source exist.
    fn source_time(&self, t: f64, length: f64) -> f64 {
        source_time(Some(&self.timing), Some(self.range), t, Some(length))
    }

    fn fade(&self, t: f64) -> f64 {
        let mut x = 1.0f64;
        for (key, since) in [("vFadeIn", t - self.range.start), ("vFadeOut", self.range.end - t)] {
            if let Some(length) = number(self.data, key).filter(|v| *v > 0.0) {
                x = x.min(since / length);
            }
        }
        x.clamp(0.0, 1.0)
    }

    /// The clip's own audio for timeline `from..to` at `rate`, with speed, loop, reverse and ramp but no gain.
    fn dry(&self, from: f64, to: f64, rate: f64) -> Stereo {
        let n = (((to - from) * rate).round() as usize).max(1);
        let speed = number(self.data, "vSpeed").filter(|v| *v != 0.0).unwrap_or(1.0);
        let ramp = self.data["vRamp"].as_str().is_some_and(|s| !s.is_empty());
        let rendered = flag(self.data, "vRev", "1") || ramp || (speed != 1.0 && !flag(self.data, "vPitch", "0"));
        // Reverse, ramps and pitch-kept speed are rendered first, then played straight.
        let retimed = rendered.then(|| self.retime(rate));
        let (buffer, buffer_rate) = match &retimed {
            Some(b) => (b, rate),
            None => (self.source, f64::from(RATE)),
        };
        let length = buffer.len() as f64 / buffer_rate;
        let (speed, anchor, start) = match retimed {
            Some(_) => (1.0, self.range.start, 0.0),
            None => (
                speed.max(0.0),
                number(self.data, "vAnchor").unwrap_or(self.range.start),
                number(self.data, "vIn").unwrap_or(0.0).max(0.0),
            ),
        };
        let end = match retimed {
            Some(_) => length,
            None => number(self.data, "vOut").filter(|b| *b > start && *b <= length).unwrap_or(length),
        };
        let looped = retimed.is_none() && !flag(self.data, "vLoop", "0") && end > start;
        let mut offset = start + (from - anchor).max(0.0) * speed;
        if looped {
            offset = start + (offset - start) % (end - start);
        }
        let mut out = Stereo::silent(n);
        for i in 0..n {
            let played = i as f64 / rate * speed;
            let mut at = offset + played;
            if looped {
                if at >= end {
                    at = start + (at - start) % (end - start);
                }
            } else if offset >= end || at >= end {
                break;
            }
            let p = at * buffer_rate;
            let (i0, frac) = (p.floor() as usize, p - p.floor());
            for (to, src) in [(&mut out.left, &buffer.left), (&mut out.right, &buffer.right)] {
                let a = f64::from(src.get(i0).copied().unwrap_or(0.0));
                let b = f64::from(src.get(i0 + 1).copied().unwrap_or(0.0));
                to[i] = (a * (1.0 - frac) + b * frac) as f32;
            }
        }
        out
    }

    /// The editor's `_mfAudioRender`: the whole clip as it sounds on the timeline. With pitch kept (`vPitch` not
    /// "0") overlapping grains are read at their own speed; otherwise samples are interpolated.
    fn retime(&self, rate: f64) -> Stereo {
        let duration = self.range.end - self.range.start;
        let n = ((duration * rate).ceil() as usize).max(1);
        let source_rate = f64::from(RATE);
        let length = self.source.len() as f64 / source_rate;
        let at = |u: f64| self.source_time(self.range.start + u, length);
        let mut out = Stereo::silent(n);
        let channels = [(&mut out.left, &self.source.left), (&mut out.right, &self.source.right)];
        if flag(self.data, "vPitch", "0") {
            for (to, src) in channels {
                for (i, to) in to.iter_mut().enumerate() {
                    let p = at(i as f64 / rate) * source_rate;
                    let (i0, frac) = (p.floor(), p - p.floor());
                    if i0 >= 0.0 && (i0 as usize) + 1 < src.len() {
                        let i0 = i0 as usize;
                        *to = (f64::from(src[i0]) * (1.0 - frac) + f64::from(src[i0 + 1]) * frac) as f32;
                    }
                }
            }
            return out;
        }
        const GRAIN: i64 = 2048;
        const STEP: i64 = GRAIN / 4;
        let window: Vec<f32> = (0..GRAIN)
            .map(|i| (0.5 - 0.5 * (TAU * i as f64 / (GRAIN - 1) as f64).cos()) as f32)
            .collect();
        for (to, src) in channels {
            let mut k = -2i64;
            while k * STEP < n as i64 + GRAIN {
                let start = k * STEP;
                let u = start as f64 / rate;
                let s0 = at(u.clamp(0.0, duration));
                let backwards = at((u + 0.01).clamp(0.0, duration)) < at((u - 0.01).clamp(0.0, duration)) - 1e-6;
                let c0 = (s0 * source_rate).round() as i64 - GRAIN / 2;
                for i in 0..GRAIN {
                    let oi = start - GRAIN / 2 + i;
                    if oi < 0 || oi >= n as i64 {
                        continue;
                    }
                    let si = if backwards { c0 + (GRAIN - 1 - i) } else { c0 + i };
                    if si >= 0 && (si as usize) < src.len() {
                        let v = f64::from(src[si as usize]) * f64::from(window[i as usize]) * 0.5;
                        to[oi as usize] = (f64::from(to[oi as usize]) + v) as f32;
                    }
                }
                k += 1;
            }
        }
        out
    }

    /// Volume, fades, volume line, ducking and pan, for audio that starts at timeline time `from`.
    fn gain_and_pan(&self, audio: &mut Stereo, duck: Option<&[f32]>, from: f64) {
        const CHUNK: usize = 240;
        let rate = f64::from(RATE);
        let length = self.source.len() as f64 / rate;
        let s = &self.settings;
        let track_gain = db_to_gain(self.track.0);
        let ducked = duck.filter(|c| s.role == Role::Music && !c.is_empty());
        let gain_at = |t: f64| {
            let mut x = self.volume * self.fade(t) * track_gain;
            let db = s.gain_db + line(&s.volume_keys, self.source_time(t, length), 0.0);
            if db != 0.0 {
                x *= db_to_gain(db);
            }
            if let Some(curve) = ducked {
                let i = ((t * 100.0).floor().max(0.0) as usize).min(curve.len() - 1);
                x *= f64::from(curve[i]);
            }
            x
        };
        let n = audio.len();
        let mut before = gain_at(from);
        for i in (0..n).step_by(CHUNK) {
            let end = (i + CHUNK).min(n);
            let after = gain_at(from + end as f64 / rate);
            let step = (after - before) / (end - i) as f64;
            let mut q = before;
            for k in i..end {
                q += step;
                audio.left[k] = (f64::from(audio.left[k]) * q) as f32;
                audio.right[k] = (f64::from(audio.right[k]) * q) as f32;
            }
            before = after;
            let pan = line(&s.pan_keys, self.source_time(from + i as f64 / rate, length), s.pan);
            let (l, r) = (&mut audio.left[i..end], &mut audio.right[i..end]);
            pan_stereo(l, r, pan.clamp(-1.0, 1.0));
            pan_stereo(l, r, self.track.1);
        }
    }
}

/// A volume or pan line at `t`.
fn line(keys: &[[f64; 2]], t: f64, default: f64) -> f64 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return default;
    };
    if t <= first[0] {
        return first[1];
    }
    if t >= last[0] {
        return last[1];
    }
    let i = keys.partition_point(|k| k[0] < t).clamp(1, keys.len() - 1);
    let (a, b) = (keys[i - 1], keys[i]);
    a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]).max(1e-9)
}

/// Equal-power stereo pan, as the Web Audio `StereoPannerNode`.
fn pan_stereo(l: &mut [f32], r: &mut [f32], p: f64) {
    if p == 0.0 {
        return;
    }
    let x = if p <= 0.0 { p + 1.0 } else { p };
    let (c, s) = ((x * PI / 2.0).cos(), (x * PI / 2.0).sin());
    for (l, r) in l.iter_mut().zip(r) {
        let (a, b) = (f64::from(*l), f64::from(*r));
        if p <= 0.0 {
            *l = (a + b * c) as f32;
            *r = (b * s) as f32;
        } else {
            *r = (b + a * s) as f32;
            *l = (a * c) as f32;
        }
    }
}

fn saved<'a>(project: &'a Project, path: &[&str]) -> &'a Value {
    let mut v = project.rest.get("doc").unwrap_or(&Value::Null);
    for key in path {
        v = &v[*key];
    }
    v
}

fn attr(project: &Project, layer: &Layer, name: &str) -> Option<String> {
    project.data_attr(&layer.id, name).ok().flatten()
}

/// The project mixer, or the defaults.
pub fn mixer(project: &Project) -> Mixer {
    Mixer::from_json(saved(project, &["p1", "audio", "p"]))
}

/// Clips that can be heard: unmuted, above zero volume, on the timeline, not silenced by mute or solo.
fn voices<'a>(project: &'a Project, mixer: &Mixer, source: &'a dyn AudioSource) -> Result<Vec<Voice<'a>>, String> {
    if project.format != Format::Project {
        return Ok(Vec::new());
    }
    let ranges = clips(project);
    let tracks = saved(project, &["p1", "trk"]);
    let on = |v: &Value| v.as_bool() == Some(true) || v.as_f64().is_some_and(|v| v != 0.0);
    let solo = tracks.as_object().is_some_and(|t| t.values().any(|v| on(&v["solo"])));
    let lane_solo = project.layers.iter().any(|l| attr(project, l, "atkS").as_deref() == Some("1"));
    let mut out = Vec::new();
    for layer in &project.layers {
        let Some(media) = layer.extra.get("media") else { continue };
        let kind = media["kind"].as_str();
        if !matches!(kind, Some("video" | "audio")) {
            continue;
        }
        let data = &media["data"];
        let Some(&range) = ranges.get(&layer.id) else { continue };
        // The editor treats a clip as muted unless `vMuted` is "0".
        if !flag(data, "vMuted", "0") {
            continue;
        }
        let volume = number(data, "vVol").map_or(1.0, |v| (v / 100.0).clamp(0.0, 1.0));
        let key = attr(project, layer, "segOf")
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| layer.id.0.clone());
        let track = &tracks[key.as_str()];
        let lane_muted = kind == Some("audio") && attr(project, layer, "atkM").as_deref() == Some("1");
        let lane_hidden = lane_solo && !(kind == Some("audio") && attr(project, layer, "atkS").as_deref() == Some("1"));
        if volume <= 0.0 || on(&track["mute"]) || (solo && !on(&track["solo"])) || lane_muted || lane_hidden {
            continue;
        }
        let Some(audio) = source.audio(&layer.id)? else { continue };
        if audio.is_empty() {
            continue;
        }
        // The copy under `p1` is restored last by the editor, so it wins.
        let text = saved(project, &["p1", "audio", "clips", &layer.id.0])
            .as_str()
            .or_else(|| data["vAud"].as_str());
        let settings = text.and_then(|s| serde_json::from_str::<Value>(s).ok()).unwrap_or_default();
        let mut timing = data.clone();
        if let Some(map) = timing.as_object_mut() {
            map.remove("vFreeze");
        }
        out.push(Voice {
            data,
            timing,
            range,
            settings: settings::Clip::from_json(&settings),
            source: audio,
            volume,
            track: mixer.tracks.get(&key).copied().unwrap_or((0.0, 0.0)),
        });
    }
    Ok(out)
}

/// The gain for music, 100 values a second over the whole timeline.
fn duck(voices: &[Voice], mixer: &Mixer, duration: f64) -> Vec<f32> {
    const SR: f64 = 16_000.0;
    let total = (duration * 100.0).ceil() as usize + 2;
    let mut active = vec![false; total];
    for v in voices.iter().filter(|v| v.settings.role == Role::Dialogue) {
        let dry = v.dry(v.range.start, v.range.end, SR);
        let mono: Vec<f32> = dry
            .left
            .iter()
            .zip(&dry.right)
            .map(|(l, r)| ((f64::from(*l) + f64::from(*r)) * 0.5) as f32)
            .collect();
        let offset = gain_to_db(v.volume) + v.settings.gain_db + v.track.0;
        for (j, e) in loudness::energy_envelope(&mono, SR).into_iter().enumerate() {
            let t = v.range.start + j as f64 / 100.0;
            if f64::from(e) + offset + gain_to_db(v.fade(t)) > mixer.duck.thr {
                let i = (t * 100.0).round();
                if i >= 0.0 && (i as usize) < total {
                    active[i as usize] = true;
                }
            }
        }
    }
    loudness::duck_curve(&active, 100.0, &mixer.duck)
}

#[derive(Debug)]
pub struct Mixdown {
    pub audio: Stereo,
    /// Gain added to reach the loudness target, dB.
    pub normalise_db: f64,
}

impl Mixdown {
    pub fn measure(&self) -> Measure {
        loudness::measure(&self.audio, f64::from(RATE))
    }
}

/// The mix of timeline seconds `from..to`. With `normalise` it is brought to the project's loudness target and held
/// under its true-peak ceiling.
pub fn mixdown(project: &Project, source: &dyn AudioSource, from: f64, to: f64, normalise: bool) -> Result<Mixdown, String> {
    let span = to - from;
    if !(span > 0.0 && span <= MAX_SECONDS && from >= 0.0) {
        return Err("the range to mix is empty or longer than two hours".into());
    }
    let rate = f64::from(RATE);
    let mixer = mixer(project);
    let voices = voices(project, &mixer, source)?;
    let duration = project.duration.as_ref().and_then(|d| d.as_f64()).unwrap_or(to);
    let curve = mixer.duck.on.then(|| duck(&voices, &mixer, duration.min(MAX_SECONDS)));
    let len = (span * rate).ceil() as usize;
    let mut mix = Stereo::silent(len);
    for v in &voices {
        let (start, end) = (v.range.start.max(from), v.range.end.min(to));
        if end <= start {
            continue;
        }
        let mut audio = v.dry(start, end, rate);
        if v.settings.needs_effects() {
            audio = dsp::process(&audio, &v.settings, rate);
        }
        v.gain_and_pan(&mut audio, curve.as_deref(), start);
        let offset = ((start - from) * rate).round() as usize;
        for (to, src) in [(&mut mix.left, &audio.left), (&mut mix.right, &audio.right)] {
            to.iter_mut().skip(offset).zip(src).for_each(|(a, b)| *a += b);
        }
    }
    let scale = |audio: &mut Stereo, gain: f64| {
        if gain != 1.0 {
            for v in audio.left.iter_mut().chain(audio.right.iter_mut()) {
                *v = (f64::from(*v) * gain) as f32;
            }
        }
    };
    scale(&mut mix, db_to_gain(mixer.master_db));
    let mut limit = mixer.limiter.on.then_some((mixer.limiter.ceil, mixer.limiter.rel));
    let mut normalise_db = 0.0;
    if normalise {
        let measured = loudness::measure(&mix, rate).integrated;
        if measured.is_finite() {
            normalise_db = mixer.loudness.lufs - measured;
            scale(&mut mix, db_to_gain(normalise_db));
        }
        limit = Some((mixer.loudness.true_peak, 120.0));
    }
    if let Some((target, release)) = limit {
        // The limiter holds sample peaks; lower its ceiling until the true peak fits.
        let mut ceil = target;
        let mut limited = Stereo::default();
        for _ in 0..3 {
            limited = loudness::limit(&mix, rate, ceil, release);
            let peak = gain_to_db(loudness::true_peak(&limited.left).max(loudness::true_peak(&limited.right)));
            if peak <= target + 0.05 {
                break;
            }
            ceil -= peak - target + 0.02;
        }
        mix = limited;
    }
    Ok(Mixdown { audio: mix, normalise_db })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tests/golden/fixtures/mix.json`, written by `tools/mix_fixture.js` from the editor's own functions.
    #[test]
    fn retiming_gain_and_pan_match_the_editor() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/fixtures/mix.json");
        let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let source = Stereo {
            left: (0..96_000)
                .map(|i| (0.5 * (TAU * 220.0 * f64::from(i) / 48_000.0).sin()) as f32)
                .collect(),
            right: (0..96_000)
                .map(|i| (0.3 * (TAU * 330.0 * f64::from(i) / 48_000.0).sin()) as f32)
                .collect(),
        };
        let stride = fixture["stride"].as_u64().unwrap() as usize;
        let check = |name: &str, got: &Stereo, want: &Value| {
            assert_eq!(got.len() as u64, want["len"].as_u64().unwrap(), "{name}: length");
            for (channel, key) in [(&got.left, "left"), (&got.right, "right")] {
                let want = want[key].as_array().unwrap();
                for (i, (g, w)) in channel.iter().step_by(stride).zip(want).enumerate() {
                    let w = w.as_f64().unwrap();
                    assert!((f64::from(*g) - w).abs() < 2e-6, "{name}: {key} {i}: {g} != {w}");
                }
            }
        };
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let data = &case["data"];
            let voice = Voice {
                data,
                timing: data.clone(),
                range: Range { start: 1.0, end: 2.5 },
                settings: settings::Clip::from_json(&case["settings"]),
                source: &source,
                volume: case["volume"].as_f64().unwrap(),
                track: (case["track"][0].as_f64().unwrap(), case["track"][1].as_f64().unwrap()),
            };
            if case["retimed"].is_object() {
                check(name, &voice.retime(48_000.0), &case["retimed"]);
            }
            let mut audio = Stereo {
                left: source.left[..72_000].to_vec(),
                right: source.right[..72_000].to_vec(),
            };
            voice.gain_and_pan(&mut audio, None, 1.0);
            check(name, &audio, &case["mixed"]);
        }
    }
}
