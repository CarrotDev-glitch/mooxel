//! A clip's video effect stack (`data-vFx`): key, effects with their regions, then the clip transform.
//! The stabiliser and automatic rolling-shutter correction need the tracker (Phases 8 and 9) and are not done.

use crate::pass::Image;
use crate::{Frame, Gpu};
use serde_json::Value;

/// Linear sizes of the passes' uniforms.
const PARAMS: usize = 33;

/// The editor's defaults for each effect, in the order the shader uses them, with its shader number.
type Spec = (&'static str, u32, &'static [(&'static str, f64, f64, f64)]);

const EFFECTS: [Spec; 12] = [
    (
        "blur",
        3,
        &[("radius", 8.0, 0.0, 60.0), ("angle", 0.0, -180.0, 180.0), ("dir", 0.0, 0.0, 1.0)],
    ),
    ("sharpen", 4, &[("amount", 1.0, 0.0, 3.0), ("radius", 1.0, 0.5, 4.0)]),
    ("denoise", 5, &[("strength", 0.5, 0.0, 1.0), ("radius", 1.5, 1.0, 3.0)]),
    (
        "grain",
        6,
        &[("amount", 0.25, 0.0, 1.0), ("size", 1.5, 1.0, 6.0), ("resp", 0.6, 0.0, 1.0)],
    ),
    (
        "glow",
        7,
        &[("thr", 0.6, 0.0, 0.98), ("radius", 20.0, 0.0, 80.0), ("amt", 1.0, 0.0, 3.0)],
    ),
    (
        "bloom",
        8,
        &[
            ("thr", 0.7, 0.0, 0.98),
            ("knee", 0.4, 0.0, 1.0),
            ("radius", 40.0, 0.0, 120.0),
            ("amt", 0.8, 0.0, 3.0),
            ("roll", 0.7, 0.0, 1.0),
        ],
    ),
    (
        "halation",
        9,
        &[
            ("thr", 0.75, 0.0, 0.98),
            ("radius", 50.0, 0.0, 160.0),
            ("amt", 0.9, 0.0, 3.0),
            ("warm", 0.8, 0.0, 1.0),
        ],
    ),
    (
        "vignette",
        10,
        &[
            ("amount", 0.5, -1.0, 1.0),
            ("size", 0.45, 0.0, 1.0),
            ("soft", 0.5, 0.0, 1.0),
            ("round", 1.0, 0.0, 1.0),
        ],
    ),
    (
        "lens",
        11,
        &[("k1", 0.2, -1.0, 1.0), ("k2", 0.0, -1.0, 1.0), ("zoom", 1.0, 0.5, 2.0)],
    ),
    ("ca", 12, &[("amount", 6.0, 0.0, 40.0)]),
    ("mosaic", 13, &[("size", 12.0, 1.0, 100.0)]),
    (
        "rs",
        14,
        &[
            ("amount", 0.0, -1.0, 1.0),
            ("amountV", 0.0, -1.0, 1.0),
            ("auto", 0.0, 0.0, 1.0),
            ("shutter", 0.6, 0.0, 1.0),
        ],
    ),
];

/// One shader per pass, indexed by the pass number in `p[0]`.
const SHADERS: [&str; 16] = [
    concat!(include_str!("videofx/common.wgsl"), include_str!("videofx/key.wgsl")),
    concat!(include_str!("videofx/common.wgsl"), include_str!("videofx/shrink.wgsl")),
    concat!(include_str!("videofx/common.wgsl"), include_str!("videofx/feather.wgsl")),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/blur.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/sharpen.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/denoise.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/grain.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/glow.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/bloom.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/halation.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/vignette.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/lens.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/ca.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/mosaic.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(
        include_str!("videofx/common.wgsl"),
        include_str!("videofx/rs.wgsl"),
        include_str!("videofx/effect.wgsl")
    ),
    concat!(include_str!("videofx/common.wgsl"), include_str!("videofx/transform.wgsl")),
];

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_bool().map(|b| f64::from(u8::from(b))))
        .filter(|v| v.is_finite())
}

/// A parameter at `t`: its keys (eased with smoothstep, held outside) over its stored value.
fn value(block: &Value, name: &str, t: f64, default: f64, min: f64, max: f64) -> f64 {
    let base = number(&block["p"][name]).unwrap_or(default).clamp(min, max);
    let mut keys: Vec<(f64, f64)> = block["k"][name]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|k| Some((number(&k[0])?, number(&k[1])?)))
        .collect();
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return base;
    };
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    let mut i = 0;
    while i + 2 < keys.len() && keys[i + 1].0 <= t {
        i += 1;
    }
    let (a, b) = (keys[i], keys[i + 1]);
    let u = (t - a.0) / (b.0 - a.0).max(1e-6);
    a.1 + (b.1 - a.1) * (u * u * (3.0 - 2.0 * u))
}

fn on(block: &Value) -> bool {
    number(&block["on"]).is_none_or(|v| v != 0.0)
}

/// Inverse of the corner pin: destination position to source position.
fn pin_inverse(p: [f64; 8]) -> [f64; 9] {
    let [x0, y0, x1, y1, x2, y2, x3, y3] = p;
    let (sx, sy) = (x0 - x1 + x2 - x3, y0 - y1 + y2 - y3);
    let nonzero = |v: f64| if v == 0.0 { 1e-9 } else { v };
    let (a, b, c, d, e, f, g, h) = if sx.abs() < 1e-9 && sy.abs() < 1e-9 {
        (x1 - x0, x2 - x1, x0, y1 - y0, y2 - y1, y0, 0.0, 0.0)
    } else {
        let (dx1, dx2, dy1, dy2) = (x1 - x2, x3 - x2, y1 - y2, y3 - y2);
        let den = nonzero(dx1 * dy2 - dx2 * dy1);
        let g = (sx * dy2 - dx2 * sy) / den;
        let h = (dx1 * sy - sx * dy1) / den;
        (x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h)
    };
    let adj = [
        e - f * h,
        c * h - b,
        b * f - c * e,
        f * g - d,
        a - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    let det = nonzero(a * adj[0] + b * adj[3] + c * adj[6]);
    adj.map(|v| v / det)
}

fn hex(s: &str) -> Option<[f32; 3]> {
    let d = s
        .strip_prefix('#')
        .filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(d, 16).ok()?;
    let [_, r, g, b] = n.to_be_bytes().map(|c| f32::from(c) / 255.0);
    Some([r, g, b])
}

/// The key stages run before the grade, everything else after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Key,
    Effects,
}

impl Gpu {
    fn videofx(&self, frame: &Image, mask: &Image, p: &[f32; PARAMS]) -> Result<Image, String> {
        let kind = p[0] as usize;
        // Only the effects read the region mask; the key stages and the transform take the frame alone.
        let inputs: &[&Image] = if (3..=14).contains(&kind) { &[frame, mask] } else { &[frame] };
        self.run(SHADERS[kind], frame.width, frame.height, inputs, &[p])
    }

    /// Runs one part of a stack at source time `t`. `layer_mask` is the clip's mask coverage, for effects whose
    /// region is the layer mask.
    pub fn video_effects(&self, frame: &Frame, stack: &Value, t: f64, part: Part, layer_mask: Option<&Frame>) -> Result<Frame, String> {
        let mask = layer_mask.map(|m| self.upload(m)).transpose()?;
        let out = self.video_effects_image(&self.upload(frame)?, stack, t, part, mask.as_ref())?;
        self.download(&out)
    }

    pub(crate) fn video_effects_image(
        &self,
        frame: &Image,
        stack: &Value,
        t: f64,
        part: Part,
        layer_mask: Option<&Image>,
    ) -> Result<Image, String> {
        let mut current = frame.clone();
        if !on(stack) {
            return Ok(current);
        }
        let white = self.cleared(1, 1, [255; 4])?;
        let mask = layer_mask.unwrap_or(&white);
        if part == Part::Key {
            let key = &stack["key"];
            if !key.is_object() || !on(key) {
                return Ok(current);
            }
            let luma = key["mode"] == "luma";
            let v = |name: &str, d: f64, lo: f64, hi: f64| value(key, name, t, d, lo, hi) as f32;
            let mut p = [0.0f32; PARAMS];
            p[2] = f32::from(u8::from(luma));
            if !luma {
                p[3] = v("sim", 0.30, 0.0, 1.0);
                p[4] = v("smooth", 0.12, 0.0, 1.0);
                p[5] = v("spill", 0.5, 0.0, 1.0);
            } else {
                p[6] = v("lo", 0.10, 0.0, 1.0);
                p[7] = v("hi", 1.0, 0.0, 1.0);
                p[8] = v("soft", 0.05, 0.0, 0.5);
            }
            p[9] = f32::from(u8::from(number(&key["inv"]).is_some_and(|v| v != 0.0)));
            p[30..33].copy_from_slice(&key["col"].as_str().and_then(hex).unwrap_or([0.0, 1.0, 0.0]));
            current = self.videofx(&current, mask, &p)?;
            let shrink = v("shrink", 0.0, -10.0, 10.0);
            let feather = v("feather", 0.0, 0.0, 20.0);
            for (kind, amount, needed) in [(1.0, shrink, shrink.abs() > 0.05), (2.0, feather, feather > 0.05)] {
                if needed {
                    let mut p = [0.0f32; PARAMS];
                    (p[0], p[2]) = (kind, amount);
                    current = self.videofx(&current, mask, &p)?;
                }
            }
            return Ok(current);
        }

        for effect in stack["fx"].as_array().into_iter().flatten().take(64) {
            let Some((name, kind, params)) = EFFECTS.iter().find(|e| effect["t"] == e.0) else {
                continue;
            };
            if !on(effect) {
                continue;
            }
            let values: Vec<f32> = params
                .iter()
                .map(|(n, d, lo, hi)| value(effect, n, t, *d, *lo, *hi) as f32)
                .collect();
            let mut p = [0.0f32; PARAMS];
            p[0] = *kind as f32;
            match *name {
                "blur" => {
                    p[2] = values[0];
                    p[3] = values[1].to_radians();
                    p[4] = f32::from(u8::from(values[2] >= 0.5));
                }
                "bloom" => {
                    p[2..6].copy_from_slice(&values[..4]);
                    p[6] = values[4];
                }
                "rs" => {
                    let (x, y) = (values[0] * 0.1, values[1] * 0.1);
                    if x.abs() < 1e-6 && y.abs() < 1e-6 {
                        continue;
                    }
                    (p[2], p[3]) = (x, y);
                }
                _ => p[2..2 + values.len()].copy_from_slice(&values),
            }
            if *name == "grain" {
                p[1] = ((t * 24.0).floor().rem_euclid(997.0) * 0.137) as f32;
            }
            let region = &effect["m"];
            let shape = number(&region["t"]).unwrap_or(0.0).round().clamp(0.0, 4.0);
            if shape > 0.0 {
                p[10] = shape as f32;
                p[11] = f32::from(u8::from(number(&region["inv"]).is_some_and(|v| v != 0.0)));
                let r = |name: &str, d: f64, lo: f64, hi: f64| value(region, name, t, d, lo, hi) as f32;
                p[12] = r("f", 0.1, 0.0, 1.0);
                p[13] = r("amt", 1.0, 0.0, 1.0);
                p[14] = r("cx", 0.5, -0.5, 1.5);
                p[15] = r("cy", 0.5, -0.5, 1.5);
                p[16] = r("w", 0.5, 0.0, 2.0);
                p[17] = r("h", 0.5, 0.0, 2.0);
                p[18] = r("lo", 0.0, 0.0, 1.0);
                p[19] = r("hi", 0.5, 0.0, 1.0);
                p[20] = r("soft", 0.05, 0.0, 0.5);
            }
            current = self.videofx(&current, mask, &p)?;
        }

        let tf = &stack["tf"];
        if tf.is_object() && on(tf) {
            let v = |name: &str, d: f64, lo: f64, hi: f64| value(tf, name, t, d, lo, hi);
            let zoom = v("zoom", 1.0, 0.1, 4.0);
            let (pan_x, pan_y) = (v("panX", 0.0, -1.0, 1.0), v("panY", 0.0, -1.0, 1.0));
            let rotation = v("rot", 0.0, -180.0, 180.0);
            let crop = ["cropL", "cropT", "cropR", "cropB"].map(|n| v(n, 0.0, 0.0, 1.0));
            let identity = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
            let pin: [f64; 8] = std::array::from_fn(|i| {
                let name = ["x0", "y0", "x1", "y1", "x2", "y2", "x3", "y3"][i];
                v(name, identity[i], -0.5, 1.5)
            });
            let neutral = (zoom - 1.0).abs() < 1e-6
                && pan_x.abs() < 1e-6
                && pan_y.abs() < 1e-6
                && rotation.abs() < 1e-5
                && crop == [0.0; 4]
                && pin == identity;
            if !neutral {
                let mut p = [0.0f32; PARAMS];
                p[0] = 15.0;
                p[2..6].copy_from_slice(&[zoom as f32, pan_x as f32, pan_y as f32, rotation.to_radians() as f32]);
                p[6..10].copy_from_slice(&crop.map(|c| c as f32));
                p[21..30].copy_from_slice(&pin_inverse(pin).map(|v| v as f32));
                current = self.videofx(&current, mask, &p)?;
            }
        }
        Ok(current)
    }
}
