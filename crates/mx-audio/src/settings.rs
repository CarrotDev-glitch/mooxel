//! Per-clip settings (`vAud`) and the project mixer (`p1.audio.p`), clamped as the editor clamps them.

use serde_json::Value;

/// A number, not text: the editor's `num`.
fn num(v: &Value, default: f64, lo: f64, hi: f64) -> f64 {
    v.as_f64().filter(|x| x.is_finite()).unwrap_or(default).clamp(lo, hi)
}

/// JavaScript truthiness.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn not_zero(v: &Value) -> bool {
    v.as_f64() != Some(0.0)
}

/// `[seconds, value]` points in time order.
fn keys(v: &Value, lo: f64, hi: f64) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| Some([q[0].as_f64()?.max(0.0), q[1].as_f64()?.clamp(lo, hi)]))
        .collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    None,
    Dialogue,
    Music,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandKind {
    HighPass,
    LowShelf,
    Bell,
    HighShelf,
    LowPass,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub kind: BandKind,
    pub f: f64,
    pub g: f64,
    pub q: f64,
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comp {
    pub on: bool,
    pub thr: f64,
    pub ratio: f64,
    pub knee: f64,
    pub atk: f64,
    pub rel: f64,
    pub mk: f64,
    pub mix: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gate {
    pub on: bool,
    pub thr: f64,
    pub rng: f64,
    pub atk: f64,
    pub hold: f64,
    pub rel: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limit {
    pub on: bool,
    pub ceil: f64,
    pub rel: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Denoise {
    pub on: bool,
    pub amt: f64,
    pub sens: f64,
    /// 48 noise band levels in dB. Without one the noise floor is estimated as it goes.
    pub prof: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hum {
    pub on: bool,
    pub f: f64,
    pub n: usize,
    pub q: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub on: bool,
    pub role: Role,
    pub gain_db: f64,
    pub pan: f64,
    /// Volume line: source seconds and dB.
    pub volume_keys: Vec<[f64; 2]>,
    /// Pan line: source seconds and -1 to 1.
    pub pan_keys: Vec<[f64; 2]>,
    pub eq_on: bool,
    pub bands: Vec<Band>,
    pub comp: Comp,
    pub gate: Gate,
    pub limiter: Limit,
    pub denoise: Denoise,
    pub hum: Hum,
}

fn default_bands() -> Vec<Band> {
    use BandKind::*;
    let band = |kind, f, q, on| Band { kind, f, g: 0.0, q, on };
    vec![
        band(HighPass, 80.0, 0.707, false),
        band(LowShelf, 120.0, 0.707, true),
        band(Bell, 400.0, 1.0, true),
        band(Bell, 1500.0, 1.0, true),
        band(Bell, 4000.0, 1.0, true),
        band(HighShelf, 9000.0, 0.707, true),
    ]
}

impl Clip {
    /// From the parsed `vAud` object. `Value::Null` gives the defaults.
    pub fn from_json(v: &Value) -> Self {
        let (eq, cp, gt, lm, dn, hm) = (&v["eq"], &v["cp"], &v["gt"], &v["lm"], &v["dn"], &v["hm"]);
        let mut bands: Vec<Band> = eq["b"]
            .as_array()
            .into_iter()
            .flatten()
            .take(8)
            .filter_map(|b| {
                let kind = match b["t"].as_str()? {
                    "hp" => BandKind::HighPass,
                    "ls" => BandKind::LowShelf,
                    "pk" => BandKind::Bell,
                    "hs" => BandKind::HighShelf,
                    "lp" => BandKind::LowPass,
                    _ => return None,
                };
                Some(Band {
                    kind,
                    f: num(&b["f"], 1000.0, 20.0, 20000.0),
                    g: num(&b["g"], 0.0, -24.0, 24.0),
                    q: num(&b["q"], 1.0, 0.1, 18.0),
                    on: not_zero(&b["on"]),
                })
            })
            .collect();
        if bands.is_empty() {
            bands = default_bands();
        }
        let prof = dn["prof"].as_array().filter(|a| a.len() == 48).and_then(|a| {
            a.iter()
                .map(|x| x.as_f64().filter(|x| x.is_finite()).map(|x| x.clamp(-140.0, 20.0)))
                .collect()
        });
        Self {
            on: not_zero(&v["on"]),
            role: match v["role"].as_str() {
                Some("dlg") => Role::Dialogue,
                Some("mus") => Role::Music,
                _ => Role::None,
            },
            gain_db: num(&v["g"], 0.0, -60.0, 24.0),
            pan: num(&v["pan"], 0.0, -1.0, 1.0),
            volume_keys: keys(&v["vk"], -60.0, 12.0),
            pan_keys: keys(&v["pk"], -1.0, 1.0),
            eq_on: truthy(&eq["on"]),
            bands,
            comp: Comp {
                on: truthy(&cp["on"]),
                thr: num(&cp["thr"], -18.0, -60.0, 0.0),
                ratio: num(&cp["ratio"], 3.0, 1.0, 20.0),
                knee: num(&cp["knee"], 6.0, 0.0, 30.0),
                atk: num(&cp["atk"], 10.0, 0.1, 200.0),
                rel: num(&cp["rel"], 120.0, 5.0, 1500.0),
                mk: num(&cp["mk"], 0.0, -12.0, 24.0),
                mix: num(&cp["mix"], 1.0, 0.0, 1.0),
            },
            gate: Gate {
                on: truthy(&gt["on"]),
                thr: num(&gt["thr"], -50.0, -90.0, -10.0),
                rng: num(&gt["rng"], -40.0, -90.0, 0.0),
                atk: num(&gt["atk"], 2.0, 0.1, 50.0),
                hold: num(&gt["hold"], 80.0, 0.0, 500.0),
                rel: num(&gt["rel"], 150.0, 5.0, 1000.0),
            },
            limiter: Limit {
                on: truthy(&lm["on"]),
                ceil: num(&lm["ceil"], -1.0, -12.0, 0.0),
                rel: num(&lm["rel"], 80.0, 5.0, 500.0),
            },
            denoise: Denoise {
                on: truthy(&dn["on"]),
                amt: num(&dn["amt"], 12.0, 0.0, 36.0),
                sens: num(&dn["sens"], 0.5, 0.0, 1.0),
                prof,
            },
            hum: Hum {
                on: truthy(&hm["on"]),
                f: num(&hm["f"], 50.0, 40.0, 70.0),
                n: (num(&hm["n"], 4.0, 1.0, 8.0) + 0.5).floor() as usize,
                q: num(&hm["q"], 35.0, 8.0, 90.0),
            },
        }
    }

    pub fn needs_effects(&self) -> bool {
        self.on && (self.eq_on || self.comp.on || self.gate.on || self.limiter.on || self.denoise.on || self.hum.on)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Duck {
    pub on: bool,
    pub amt: f64,
    pub thr: f64,
    pub look: f64,
    pub hold: f64,
    pub atk: f64,
    pub rel: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    pub lufs: f64,
    pub true_peak: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mixer {
    pub master_db: f64,
    pub limiter: Limit,
    pub duck: Duck,
    pub loudness: Loudness,
    /// Track fader in dB and pan, by the track's root layer id.
    pub tracks: std::collections::BTreeMap<String, (f64, f64)>,
}

impl Mixer {
    pub fn from_json(v: &Value) -> Self {
        let (m, d, n) = (&v["master"], &v["duck"], &v["norm"]);
        let lim = &m["lim"];
        Self {
            master_db: num(&m["g"], 0.0, -60.0, 12.0),
            limiter: Limit {
                on: truthy(&lim["on"]),
                ceil: num(&lim["ceil"], -1.0, -12.0, 0.0),
                rel: num(&lim["rel"], 80.0, 5.0, 500.0),
            },
            duck: Duck {
                on: truthy(&d["on"]),
                amt: num(&d["amt"], 12.0, 0.0, 36.0),
                thr: num(&d["thr"], -40.0, -70.0, -10.0),
                look: num(&d["look"], 0.15, 0.0, 1.0),
                hold: num(&d["hold"], 0.4, 0.0, 3.0),
                atk: num(&d["atk"], 0.08, 0.01, 1.0),
                rel: num(&d["rel"], 0.6, 0.05, 3.0),
            },
            loudness: Loudness {
                lufs: num(&n["lufs"], -14.0, -40.0, -6.0),
                true_peak: num(&n["tp"], -1.0, -9.0, 0.0),
            },
            tracks: v["trk"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, t)| (k.clone(), (num(&t["g"], 0.0, -60.0, 12.0), num(&t["pan"], 0.0, -1.0, 1.0))))
                .collect(),
        }
    }
}
