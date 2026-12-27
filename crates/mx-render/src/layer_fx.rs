//! The editor's layer effects (`data-mfx` stacks). Mesh warp, puppet pin and liquify are video tools
//! (Phase 8), and the character modes of reveal need text (Phase 6).

use crate::buffer::{over, premultiply, rounded_coverage, straight, Buffer, Rgba};
use crate::css;
use crate::style::Filter;
use crate::turbulence::Turbulence;
use serde_json::{Map, Value};

/// One effect with its values at the current time. Missing values take the editor's defaults.
#[derive(Debug, Clone)]
pub struct Effect {
    pub id: String,
    pub values: Map<String, Value>,
}

pub const IDS: [&str; 29] = [
    "gblur",
    "dblur",
    "sharpen",
    "bc",
    "hsl",
    "tint",
    "bw",
    "sepia",
    "invert",
    "exposure",
    "posterize",
    "threshold",
    "fill",
    "glow",
    "shadow",
    "bloom",
    "outline",
    "mosaic",
    "emboss",
    "echo",
    "chroma",
    "glitch",
    "wave",
    "turb",
    "reveal",
    "grain",
    "scan",
    "vig",
    "half",
];

/// Ids that exist in the editor but are not drawn here.
pub const NOT_PORTED: [&str; 4] = ["warp0", "puppet", "meshwarp", "liquify"];

impl Effect {
    fn num(&self, key: &str, default: f64, min: f64, max: f64) -> f64 {
        let v = self.values.get(key);
        let v = v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
        v.filter(|v| v.is_finite()).unwrap_or(default).clamp(min, max)
    }

    fn text<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.values.get(key).and_then(Value::as_str).unwrap_or(default)
    }

    fn colour(&self, key: &str, default: &str) -> Rgba {
        css::colour(self.text(key, default))
            .or_else(|_| css::colour(default))
            .unwrap_or([0.0, 0.0, 0.0, 1.0])
    }

    /// How far, in CSS pixels, this effect can paint outside the box.
    pub fn spread(&self) -> f64 {
        match self.id.as_str() {
            "gblur" => self.num("amt", 20.0, 0.0, 100.0) * 0.9 + 2.0,
            "dblur" => self.num("len", 30.0, 0.0, 100.0) * 1.2 + 2.0,
            "glow" => self.num("r", 40.0, 0.0, 100.0) * 1.8 + 4.0,
            "shadow" => self.num("d", 20.0, 0.0, 100.0) * 0.5 + self.num("bl", 30.0, 0.0, 100.0) * 1.5 + 4.0,
            "bloom" => self.num("amt", 50.0, 0.0, 100.0) * 0.9 + 4.0,
            "outline" => self.num("w", 3.0, 0.0, 20.0) + 2.0,
            "echo" => self.num("cnt", 3.0, 1.0, 5.0) * self.num("len", 20.0, 0.0, 100.0) * 0.25 + 4.0,
            "chroma" => self.num("amt", 35.0, 0.0, 100.0) * 0.12 + 3.0,
            "glitch" => self.num("amt", 55.0, 0.0, 100.0) * 0.45 + 3.0,
            "wave" => self.num("amp", 20.0, 0.0, 100.0) * 0.7 + 3.0,
            "turb" => self.num("amt", 40.0, 0.0, 200.0) * 0.5 + 3.0,
            _ => 0.0,
        }
    }
}

/// The outline of the layer's element, in output pixels.
#[derive(Debug, Clone, Copy, Default)]
pub struct Shape {
    pub border: f64,
    pub radii: [f64; 4],
    pub ellipse: bool,
}

/// Effects the editor paints as an element on top of the layer's content.
const OVERLAYS: [&str; 3] = ["scan", "vig", "half"];

/// Applies a layer's effects in the editor's painting order, which is not the order of the list:
/// overlays are children of the element, so every filter is applied over them; `base` (the layer's own CSS
/// filter) comes next, then the effect filters in list order; a reveal is a CSS mask, so it comes last, and
/// only the last one in the list that hides anything counts. Returns the ids that are not drawn.
pub fn apply_stack<'a>(buffer: &mut Buffer, effects: &'a [Effect], f: Frame, shape: Shape, base: impl FnOnce(&mut Buffer)) -> Vec<&'a str> {
    let mut unknown = Vec::new();
    for effect in effects.iter().filter(|e| OVERLAYS.contains(&e.id.as_str())) {
        overlay(buffer, effect, f, shape);
    }
    base(buffer);
    for effect in effects {
        let id = effect.id.as_str();
        if id != "reveal" && !OVERLAYS.contains(&id) && !apply(buffer, effect, f) {
            unknown.push(id);
        }
    }
    let hides = |e: &&Effect| e.id == "reveal" && e.num("p", 60.0, 0.0, 100.0) < 99.99;
    if let Some(effect) = effects.iter().rev().find(hides) {
        apply(buffer, effect, f);
    }
    unknown
}

/// Where the box is inside the buffer, and the scale.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub origin: [f64; 2],
    pub size: [f64; 2],
    /// Output pixels per CSS pixel.
    pub px: f64,
    /// Seconds.
    pub time: f64,
}

impl Frame {
    /// Position inside the box in CSS pixels.
    fn local(&self, x: usize, y: usize) -> [f64; 2] {
        [
            (x as f64 + 0.5 - self.origin[0]) / self.px,
            (y as f64 + 0.5 - self.origin[1]) / self.px,
        ]
    }

    fn inside(&self, x: usize, y: usize) -> bool {
        let [u, v] = self.local(x, y);
        u >= 0.0 && v >= 0.0 && u < self.size[0] / self.px && v < self.size[1] / self.px
    }
}

fn hash(x: f64) -> f64 {
    let x = (x * 127.1 + 311.7).sin() * 43758.5453;
    x - x.floor()
}

fn mix(a: &mut Buffer, b: &Buffer, amount: f32) {
    for (x, y) in a.data.iter_mut().zip(&b.data) {
        *x = std::array::from_fn(|i| y[i] * amount + x[i] * (1.0 - amount));
    }
}

fn convolve(source: &Buffer, kernel: [f32; 9]) -> Buffer {
    source.generate(|x, y| {
        let mut sum = [0.0f32; 3];
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                // SVG applies the kernel turned half a circle.
                let k = kernel[((1 - dy) * 3 + 1 - dx) as usize];
                let cx = (x as isize + dx).clamp(0, source.width as isize - 1);
                let cy = (y as isize + dy).clamp(0, source.height as isize - 1);
                let c = straight(source.get(cx, cy));
                for i in 0..3 {
                    sum[i] += k * c[i];
                }
            }
        }
        let a = source.data[y * source.width + x][3];
        premultiply([sum[0].clamp(0.0, 1.0), sum[1].clamp(0.0, 1.0), sum[2].clamp(0.0, 1.0), a])
    })
}

/// Red moves one way, green and blue the other, and the two are screened together.
fn split(source: &Buffer, dx: f64, dy: f64, shift: f64) -> Buffer {
    source.generate(|x, y| {
        let at = |ox: f64, oy: f64| straight(source.sample(x as f64 + 0.5 - ox, y as f64 + 0.5 - oy));
        let r = at(-dx + shift, -dy);
        let gb = at(dx + shift, dy);
        let a = premultiply([r[0], 0.0, 0.0, r[3]]);
        let b = premultiply([0.0, gb[1], gb[2], gb[3]]);
        std::array::from_fn(|i| a[i] + b[i] - a[i] * b[i])
    })
}

fn displace(source: &Buffer, scale: f64, map: impl Fn(usize, usize) -> [f32; 2]) -> Buffer {
    source.generate(|x, y| {
        let m = map(x, y);
        source.sample(
            x as f64 + 0.5 + scale * (f64::from(m[0]) - 0.5),
            y as f64 + 0.5 + scale * (f64::from(m[1]) - 0.5),
        )
    })
}

/// Applies one effect. Returns false if the id is not one this module draws.
pub fn apply(buffer: &mut Buffer, effect: &Effect, f: Frame) -> bool {
    let e = effect;
    let px = f.px;
    match e.id.as_str() {
        "gblur" => buffer.filter(Filter::Blur(e.num("amt", 20.0, 0.0, 100.0) * 0.3), px),
        "dblur" => {
            let l = e.num("len", 30.0, 0.0, 100.0) * 0.4 * px;
            let dir = e.text("dir", "h");
            buffer.blur(if dir == "v" { 0.0 } else { l }, if dir == "h" { 0.0 } else { l });
        }
        "sharpen" => {
            let a = (e.num("amt", 50.0, 0.0, 100.0) / 100.0 * 0.9) as f32;
            if a > 0.0 {
                *buffer = convolve(buffer, [0.0, -a, 0.0, -a, 1.0 + 4.0 * a, -a, 0.0, -a, 0.0]);
            }
        }
        "bc" => {
            let (b, c) = (e.num("b", 0.0, -100.0, 100.0), e.num("c", 25.0, -100.0, 100.0));
            if b != 0.0 || c != 0.0 {
                buffer.filter(Filter::Brightness((100.0 + b) / 100.0), px);
                buffer.filter(Filter::Contrast((100.0 + c) / 100.0), px);
            }
        }
        "hsl" => {
            let h = e.num("h", 0.0, -180.0, 180.0);
            let (s, l) = (e.num("s", 30.0, -100.0, 100.0), e.num("l", 0.0, -100.0, 100.0));
            if h != 0.0 || s != 0.0 || l != 0.0 {
                buffer.filter(Filter::HueRotate(h), px);
                buffer.filter(Filter::Saturate((100.0 + s) / 100.0), px);
                buffer.filter(Filter::Brightness((100.0 + l) / 100.0), px);
            }
        }
        "bw" => buffer.filter(Filter::Grayscale(e.num("amt", 100.0, 0.0, 100.0) / 100.0), px),
        "sepia" => buffer.filter(Filter::Sepia(e.num("amt", 80.0, 0.0, 100.0) / 100.0), px),
        "invert" => buffer.filter(Filter::Invert(e.num("amt", 100.0, 0.0, 100.0) / 100.0), px),
        "tint" => {
            let (a, b) = (e.colour("c1", "#1B1464"), e.colour("c2", "#FF4D6D"));
            let amount = (e.num("amt", 100.0, 0.0, 100.0) / 100.0) as f32;
            if amount > 0.0 {
                let mut mapped = buffer.clone();
                mapped.map(|c| {
                    let y = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
                    std::array::from_fn(|i| if i == 3 { c[3] } else { a[i] + (b[i] - a[i]) * y })
                });
                mix(buffer, &mapped, amount);
            }
        }
        "exposure" => {
            let ex = e.num("ex", 0.5, -3.0, 3.0);
            let gm = e.num("gm", 1.0, 0.2, 3.0);
            if ex != 0.0 || gm != 1.0 {
                let (amplitude, power) = ((2.0f64).powf(ex) as f32, (1.0 / gm) as f32);
                buffer.map(|c| std::array::from_fn(|i| if i == 3 { c[3] } else { amplitude * c[i].powf(power) }));
            }
        }
        "posterize" => {
            let n = e.num("lv", 5.0, 2.0, 32.0).round() as f32;
            buffer.map(|c| {
                std::array::from_fn(|i| {
                    if i == 3 {
                        c[3]
                    } else {
                        (c[i] * n).floor().min(n - 1.0) / (n - 1.0)
                    }
                })
            });
        }
        "threshold" => {
            let intercept = (0.5 - 60.0 * e.num("lv", 50.0, 0.0, 100.0) / 100.0) as f32;
            buffer.map(|c| {
                let v = 60.0 * (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) + intercept;
                [v, v, v, c[3]]
            });
        }
        "fill" => {
            let colour = e.colour("c", "#FF4D6D");
            let amount = (e.num("o", 100.0, 0.0, 100.0) / 100.0) as f32;
            if amount > 0.0 {
                let mut flat = buffer.clone();
                for c in &mut flat.data {
                    *c = premultiply([colour[0], colour[1], colour[2], c[3]]);
                }
                mix(buffer, &flat, amount);
            }
        }
        "glow" => {
            let colour = e.colour("c", "#8FB0FF");
            let (r, a) = (e.num("r", 40.0, 0.0, 100.0), (e.num("i", 75.0, 0.0, 100.0) / 100.0) as f32);
            if r > 0.0 && a > 0.0 {
                for (size, alpha) in [(0.12, a), (0.3, a), (0.6, a * 0.6)] {
                    buffer.drop_shadow(0.0, 0.0, r * size * px, [colour[0], colour[1], colour[2], alpha]);
                }
            }
        }
        "shadow" => {
            let colour = e.colour("c", "#000000");
            let a = (e.num("o", 60.0, 0.0, 100.0) / 100.0) as f32;
            if a > 0.0 {
                let angle = e.num("dir", 90.0, -180.0, 180.0).to_radians();
                let d = e.num("d", 20.0, 0.0, 100.0) * 0.5 * px;
                let sigma = e.num("bl", 30.0, 0.0, 100.0) * 0.5 * px;
                buffer.drop_shadow(angle.cos() * d, angle.sin() * d, sigma, [colour[0], colour[1], colour[2], a]);
            }
        }
        "bloom" => {
            let amt = e.num("amt", 50.0, 0.0, 100.0);
            if amt > 0.0 {
                buffer.filter(Filter::Brightness(1.0 + amt * 0.003), px);
                buffer.filter(Filter::Saturate(1.0 + amt * 0.004), px);
                buffer.drop_shadow(0.0, 0.0, amt * 0.3 * px, [1.0, 1.0, 1.0, (amt * 0.005) as f32]);
            }
        }
        "outline" => {
            let colour = e.colour("c", "#FFFFFF");
            let w = e.num("w", 3.0, 0.0, 20.0);
            if w > 0.0 {
                let mut grown = buffer.clone();
                grown.data.iter_mut().for_each(|c| *c = [0.0, 0.0, 0.0, c[3]]);
                grown.dilate((w * px).round() as usize);
                for (c, g) in buffer.data.iter_mut().zip(grown.data) {
                    *c = over(*c, premultiply([colour[0], colour[1], colour[2], g[3]]));
                }
            }
        }
        "mosaic" => {
            let block = (2.0 * (e.num("sz", 12.0, 2.0, 60.0) / 2.0).round()).max(2.0);
            let source = buffer.clone();
            *buffer = source.generate(|x, y| {
                let [u, v] = f.local(x, y);
                let columns = (f.size[0] / px / block).ceil() * block;
                let rows = (f.size[1] / px / block).ceil() * block;
                if u < 0.0 || v < 0.0 || u >= columns || v >= rows {
                    return [0.0; 4];
                }
                // The maximum of the four pixels round the block's centre.
                let centre = |t: f64| (t / block).floor() * block + block / 2.0;
                let mut out = [0.0f32; 4];
                for (dx, dy) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                    let s = source.sample(f.origin[0] + (centre(u) + dx) * px, f.origin[1] + (centre(v) + dy) * px);
                    out = std::array::from_fn(|i| out[i].max(s[i]));
                }
                out
            });
        }
        "emboss" => {
            let a = (e.num("amt", 70.0, 0.0, 100.0) / 100.0) as f32;
            if a > 0.0 {
                let relief = convolve(buffer, [-2.0, -1.0, 0.0, -1.0, 1.0, 1.0, 0.0, 1.0, 2.0]);
                mix(buffer, &relief, a);
            }
        }
        "echo" => {
            let colour = e.colour("c", "#FFFFFF");
            let a = (e.num("o", 50.0, 0.0, 100.0) / 100.0) as f32;
            let len = e.num("len", 20.0, 0.0, 100.0);
            if a > 0.0 && len > 0.0 {
                let angle = e.num("dir", 180.0, -180.0, 180.0).to_radians();
                let (dx, dy) = (angle.cos() * len * 0.25 * px, angle.sin() * len * 0.25 * px);
                for _ in 0..e.num("cnt", 3.0, 1.0, 5.0).round() as usize {
                    buffer.drop_shadow(dx, dy, 0.4 * px, [colour[0], colour[1], colour[2], a]);
                }
            }
        }
        "chroma" => {
            let d = e.num("amt", 35.0, 0.0, 100.0) * 0.12 * px;
            if d > 0.0 {
                let angle = e.num("ang", 0.0, -180.0, 180.0).to_radians();
                *buffer = split(buffer, angle.cos() * d, angle.sin() * d, 0.0);
            }
        }
        "glitch" => {
            let amt = e.num("amt", 55.0, 0.0, 100.0);
            let (spd, seed) = (e.num("spd", 3.0, 0.2, 10.0), e.num("seed", 1.0, 0.0, 100.0));
            let slot = (f.time * spd * 4.0).floor();
            let a = amt / 100.0;
            if a > 0.0 && hash(slot * 7.13 + seed) <= 0.18 + a * 0.62 {
                let jx = (hash(slot * 3.77 + seed + 9.0) - 0.5) * 2.0 * amt * 0.22;
                let d = amt * 0.14 * (0.45 + hash(slot * 5.31 + seed + 4.0));
                let dy = (hash(slot * 1.93 + seed + 2.0) - 0.5) * amt * 0.05;
                *buffer = split(buffer, d * px, dy * px, jx * px);
            }
        }
        "wave" => {
            let amp = e.num("amp", 20.0, 0.0, 100.0);
            if amp > 0.0 {
                let fq = 0.002 + e.num("fq", 25.0, 1.0, 100.0) * 0.0008;
                let ev = 1.0 + e.num("ev", 0.0, 0.0, 360.0) * 0.0011;
                let dir = e.text("dir", "b");
                let frequency = match dir {
                    "h" => [0.0, fq * ev],
                    "v" => [fq * ev, 0.0],
                    _ => [fq, fq * ev],
                };
                let noise = Turbulence::new(3);
                *buffer = displace(buffer, amp * 1.4 * px, |x, y| {
                    let [u, v] = f.local(x, y);
                    let n = noise.at(u, v, frequency, 2, true);
                    match dir {
                        "h" => [n[0], 0.5],
                        "v" => [0.5, n[1]],
                        _ => [n[0], n[1]],
                    }
                });
            }
        }
        "turb" => {
            let amt = e.num("amt", 40.0, 0.0, 200.0);
            if amt > 0.0 {
                let fq = 0.4 / e.num("sz", 30.0, 1.0, 100.0);
                let ev = 1.0 + e.num("ev", 0.0, 0.0, 360.0) * 0.0011;
                let octaves = e.num("oct", 2.0, 1.0, 5.0).round() as u32;
                let noise = Turbulence::new(7);
                *buffer = displace(buffer, amt * px, |x, y| {
                    let [u, v] = f.local(x, y);
                    let n = noise.at(u, v, [fq, fq * ev], octaves, false);
                    [n[0], n[1]]
                });
            }
        }
        "reveal" => {
            let p = e.num("p", 60.0, 0.0, 100.0);
            if p < 99.99 {
                let soft = if e.text("mode", "type") == "char" { 14.0 } else { 0.0 };
                let edge = p / 100.0 * (100.0 + soft);
                for y in 0..buffer.height {
                    for x in 0..buffer.width {
                        let at = f.local(x, y)[0] * px / f.size[0] * 100.0;
                        // A CSS mask does not reach outside the box, so shadows and glow are cut off there.
                        let cover = if p <= 0.0 || !f.inside(x, y) {
                            0.0
                        } else if soft > 0.0 {
                            ((edge - at) / soft).clamp(0.0, 1.0)
                        } else {
                            f64::from(u8::from(at < edge))
                        };
                        buffer.data[y * buffer.width + x] = buffer.data[y * buffer.width + x].map(|v| v * cover as f32);
                    }
                }
            }
        }
        "grain" => {
            let a = (e.num("amt", 40.0, 0.0, 100.0) / 100.0) as f32;
            if a > 0.0 {
                let animate = e
                    .values
                    .get("an")
                    .is_none_or(|v| v.as_bool() != Some(false) && v.as_f64() != Some(0.0));
                let seed = if animate { (f.time * 24.0).floor() as i64 % 997 } else { 1 };
                let frequency = 1.0 / (e.num("sz", 2.0, 1.0, 10.0).max(0.5) * 1.15);
                let coloured = e.text("mode", "m") == "c";
                let noise = Turbulence::new(seed);
                let source = buffer.clone();
                *buffer = source.generate(|x, y| {
                    let below = source.data[y * source.width + x];
                    let [u, v] = f.local(x, y);
                    let n = noise.at(u, v, [frequency; 2], 2, true);
                    let n = if coloured { n } else { [n[0]; 4] };
                    let alpha = a * below[3];
                    let grain: [f32; 3] = std::array::from_fn(|i| (2.4 * n[i] - 0.7).clamp(0.0, 1.0));
                    // Overlay blend of the grain over the layer.
                    let base = straight(below);
                    let mut out = [0.0f32; 4];
                    for i in 0..3 {
                        let (b, s) = (base[i], grain[i]);
                        let blended = if b <= 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) };
                        out[i] = s * alpha * (1.0 - below[3]) + below[i] * (1.0 - alpha) + alpha * below[3] * blended;
                    }
                    out[3] = alpha + below[3] * (1.0 - alpha);
                    out
                });
            }
        }
        _ => return overlay(buffer, e, f, Shape::default()),
    }
    true
}

/// One of [`OVERLAYS`]. The element fills the padding box and takes the box's rounded corners.
fn overlay(buffer: &mut Buffer, e: &Effect, f: Frame, shape: Shape) -> bool {
    let inner = f.size.map(|v| (v - 2.0 * shape.border).max(0.0));
    let (w, h) = (inner[0] / f.px, inner[1] / f.px);
    let half = inner.map(|v| v / 2.0);
    let corners = shape.radii.map(|r| (r - shape.border).max(0.0));
    let multiply = e.id == "half";
    let paint: Box<dyn Fn(f64, f64) -> Rgba> = match e.id.as_str() {
        "scan" => {
            let o = e.num("o", 35.0, 0.0, 100.0);
            let c = e.colour("c", "#000000");
            let sp = e.num("sp", 4.0, 2.0, 24.0);
            let th = sp * e.num("th", 50.0, 1.0, 90.0) / 100.0;
            let off = e.num("off", 0.0, 0.0, 200.0).rem_euclid(sp);
            let across = e.text("dir", "h") != "v";
            Box::new(move |u, v| {
                let at = (if across { v } else { u } - off).rem_euclid(sp);
                [c[0], c[1], c[2], if at < th { (o / 100.0) as f32 } else { 0.0 }]
            })
        }
        "vig" => {
            let amt = e.num("amt", 60.0, 0.0, 100.0);
            let c = e.colour("c", "#000000");
            let size = e.num("sz", 35.0, 0.0, 95.0) / 100.0;
            let circle = e.text("shape", "e") == "c";
            Box::new(move |u, v| {
                let (x, y) = (u - w / 2.0, v - h / 2.0);
                // Farthest corner: a circle through it, or an ellipse of the box's proportions through it.
                let t = if circle {
                    x.hypot(y) / (w / 2.0).hypot(h / 2.0)
                } else {
                    (x / (w / 2.0)).hypot(y / (h / 2.0)) / std::f64::consts::SQRT_2
                };
                let a = ((t - size) / (1.0 - size)).clamp(0.0, 1.0) * amt / 100.0;
                [c[0], c[1], c[2], a as f32]
            })
        }
        "half" => {
            let o = e.num("o", 60.0, 0.0, 100.0);
            let c = e.colour("c", "#000000");
            let sz = e.num("sz", 6.0, 3.0, 24.0);
            let r = e.num("r", 35.0, 5.0, 60.0);
            Box::new(move |u, v| {
                let (x, y) = (u.rem_euclid(sz) - sz / 2.0, v.rem_euclid(sz) - sz / 2.0);
                let at = x.hypot(y) / (sz / 2.0 * std::f64::consts::SQRT_2) * 100.0;
                let a = ((r + 9.0 - at) / 9.0).clamp(0.0, 1.0) * o / 100.0;
                [c[0], c[1], c[2], a as f32]
            })
        }
        _ => return false,
    };
    for y in 0..buffer.height {
        for x in 0..buffer.width {
            let from_centre = [
                x as f64 + 0.5 - f.origin[0] - f.size[0] / 2.0,
                y as f64 + 0.5 - f.origin[1] - f.size[1] / 2.0,
            ];
            let cover = if half[0] > 0.0 && half[1] > 0.0 {
                rounded_coverage(from_centre, half, corners, shape.ellipse)
            } else {
                0.0
            };
            if cover <= 0.0 {
                continue;
            }
            let [u, v] = f.local(x, y).map(|v| v - shape.border / f.px);
            let mut top = paint(u, v);
            top[3] *= cover as f32;
            let slot = &mut buffer.data[y * buffer.width + x];
            *slot = if multiply {
                let base = straight(*slot);
                let mut out = [0.0; 4];
                for i in 0..3 {
                    out[i] = top[i] * top[3] * (1.0 - slot[3]) + slot[i] * (1.0 - top[3]) + top[3] * slot[3] * top[i] * base[i];
                }
                out[3] = top[3] + slot[3] * (1.0 - top[3]);
                out
            } else {
                over(premultiply(top), *slot)
            };
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ORANGE: Rgba = [0.8, 0.4, 0.2, 1.0];
    const BLUE: Rgba = [0.1, 0.2, 0.6, 1.0];

    /// A 40x40 box at (20, 20) of an 80x80 buffer: left half orange, right half blue.
    fn card() -> Buffer {
        Buffer::new(80, 80).generate(|x, y| match (x, y) {
            (20..40, 20..60) => ORANGE,
            (40..60, 20..60) => BLUE,
            _ => [0.0; 4],
        })
    }

    fn frame() -> Frame {
        Frame {
            origin: [20.0, 20.0],
            size: [40.0, 40.0],
            px: 1.0,
            time: 0.5,
        }
    }

    fn effect(id: &str, values: Value) -> Effect {
        Effect {
            id: id.into(),
            values: values.as_object().unwrap().clone(),
        }
    }

    fn run(id: &str, values: Value) -> Buffer {
        let mut out = card();
        assert!(apply(&mut out, &effect(id, values), frame()), "{id} is not drawn");
        out
    }

    fn at(b: &Buffer, x: usize, y: usize) -> Rgba {
        b.data[y * b.width + x]
    }

    fn near(got: Rgba, want: Rgba) {
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02), "{got:?} is not {want:?}");
    }

    fn difference(a: &Buffer, b: &Buffer) -> usize {
        let changed = |(p, q): &(&Rgba, &Rgba)| p.iter().zip(q.iter()).any(|(a, b)| (a - b).abs() > 0.01);
        a.data.iter().zip(&b.data).filter(changed).count()
    }

    #[test]
    fn every_effect_changes_the_picture_at_its_defaults() {
        for id in IDS {
            // Glitch only fires in some time slots, and these two default to a small change.
            let values = match id {
                "glitch" => json!({"amt": 100}),
                _ => json!({}),
            };
            let time = if id == "glitch" {
                (0..100).map(|i| f64::from(i) / 10.0).find(|t| {
                    let mut b = card();
                    apply(&mut b, &effect(id, values.clone()), Frame { time: *t, ..frame() });
                    difference(&card(), &b) > 0
                })
            } else {
                Some(0.5)
            };
            let time = time.unwrap_or_else(|| panic!("{id} never fires"));
            let mut out = card();
            assert!(apply(&mut out, &effect(id, values), Frame { time, ..frame() }), "{id}");
            assert!(difference(&card(), &out) > 0, "{id} changed nothing");
            assert!(out.data.iter().flatten().all(|v| v.is_finite()), "{id}");
        }
        for id in NOT_PORTED {
            assert!(!apply(&mut card(), &effect(id, json!({})), frame()), "{id}");
        }
    }

    #[test]
    fn colour_effects_give_the_expected_values() {
        near(at(&run("invert", json!({})), 30, 30), [0.2, 0.6, 0.8, 1.0]);
        let grey = 0.2126 * 0.8 + 0.7152 * 0.4 + 0.0722 * 0.2;
        near(at(&run("bw", json!({})), 30, 30), [grey, grey, grey, 1.0]);
        near(at(&run("fill", json!({"c": "#00ff00"})), 30, 30), [0.0, 1.0, 0.0, 1.0]);
        near(
            at(&run("tint", json!({"c1": "#000000", "c2": "#000000"})), 30, 30),
            [0.0, 0.0, 0.0, 1.0],
        );
        near(at(&run("exposure", json!({"ex": -1})), 30, 30), [0.4, 0.2, 0.1, 1.0]);
        near(at(&run("posterize", json!({"lv": 2})), 30, 30), [1.0, 0.0, 0.0, 1.0]);
        near(at(&run("threshold", json!({})), 30, 30), [0.0, 0.0, 0.0, 1.0]);
        near(at(&run("threshold", json!({"lv": 20})), 30, 30), [1.0, 1.0, 1.0, 1.0]);
        // Brightness then contrast: 0.8 * 1.0, then (0.8 - 0.5) * 1.25 + 0.5.
        near(at(&run("bc", json!({})), 30, 30), [0.875, 0.375, 0.125, 1.0]);
        let sat = run("hsl", json!({"s": -100}));
        assert!((at(&sat, 30, 30)[0] - at(&sat, 30, 30)[2]).abs() < 0.02);
        let sepia = at(&run("sepia", json!({})), 30, 30);
        assert!(sepia[0] > sepia[1] && sepia[1] > sepia[2], "{sepia:?}");
    }

    #[test]
    fn spreading_effects_reach_outside_the_box() {
        for id in ["gblur", "dblur", "glow", "shadow", "bloom", "outline", "echo"] {
            let out = run(id, json!({}));
            let outside = out.data.iter().enumerate().any(|(i, c)| {
                let (x, y) = (i % 80, i / 80);
                c[3] > 0.01 && !((20..60).contains(&x) && (20..60).contains(&y))
            });
            assert!(outside, "{id}");
        }
        // Horizontal blur leaves the top and bottom edges hard.
        let out = run("dblur", json!({"dir": "h"}));
        assert!(at(&out, 30, 19)[3] == 0.0 && at(&out, 19, 30)[3] > 0.1);
        near(at(&run("outline", json!({"c": "#00ff00"})), 18, 40), [0.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn local_effects_change_the_right_places() {
        let edge = run("sharpen", json!({}));
        near(at(&edge, 30, 30), ORANGE);
        assert!(at(&edge, 39, 30)[0] > ORANGE[0] + 0.05);
        let relief = run("emboss", json!({}));
        assert!(difference(&card(), &relief) > 40);
        // Blocks are flat.
        let mosaic = run("mosaic", json!({"sz": 10}));
        near(at(&mosaic, 20, 20), at(&mosaic, 29, 29));
        let split = run("chroma", json!({"amt": 100}));
        // Red is taken from 12 pixels to the right, green and blue from 12 to the left.
        near(at(&split, 40, 30), [BLUE[0], ORANGE[1], ORANGE[2], 1.0]);
        for id in ["wave", "turb"] {
            assert!(difference(&card(), &run(id, json!({}))) > 40, "{id}");
        }
    }

    #[test]
    fn grain_moves_only_when_animated() {
        let later = Frame { time: 1.5, ..frame() };
        for (animate, moves) in [(true, true), (false, false)] {
            let e = effect("grain", json!({ "an": animate }));
            let (mut a, mut b) = (card(), card());
            apply(&mut a, &e, frame());
            apply(&mut b, &e, later);
            assert_eq!(difference(&a, &b) > 0, moves);
            assert_eq!(at(&a, 5, 5)[3], 0.0);
        }
    }

    #[test]
    fn overlays_stay_on_the_element() {
        for id in OVERLAYS {
            let out = run(id, json!({}));
            assert_eq!(at(&out, 5, 5)[3], 0.0, "{id}");
        }
        let scan = run("scan", json!({"o": 100}));
        near(at(&scan, 30, 20), [0.0, 0.0, 0.0, 1.0]);
        near(at(&scan, 30, 23), ORANGE);
        let vig = run("vig", json!({"amt": 100}));
        assert!(at(&vig, 20, 20)[0] < 0.1);
        near(at(&vig, 39, 39), ORANGE);
    }

    #[test]
    fn overlays_follow_rounded_corners_and_borders() {
        // A vignette on a circle must not paint the square's corners.
        let shape = Shape {
            border: 0.0,
            radii: [20.0; 4],
            ellipse: true,
        };
        let mut out = Buffer::new(80, 80);
        let list = [effect("vig", json!({"amt": 100, "sz": 0}))];
        apply_stack(&mut out, &list, frame(), shape, |_| {});
        assert_eq!(at(&out, 21, 21)[3], 0.0);
        assert!(at(&out, 22, 40)[3] > 0.5);
        // The overlay fills the padding box, inside the border.
        let shape = Shape {
            border: 4.0,
            ..Shape::default()
        };
        let mut out = card();
        apply_stack(&mut out, &[effect("scan", json!({"o": 100}))], frame(), shape, |_| {});
        near(at(&out, 30, 20), ORANGE);
        near(at(&out, 30, 24), [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn filters_go_over_overlays_whatever_the_list_order() {
        let scan = effect("scan", json!({"o": 100}));
        let invert = effect("invert", json!({}));
        for list in [[scan.clone(), invert.clone()], [invert, scan]] {
            let mut out = card();
            assert!(apply_stack(&mut out, &list, frame(), Shape::default(), |_| {}).is_empty());
            near(at(&out, 30, 20), [1.0, 1.0, 1.0, 1.0]);
        }
    }

    #[test]
    fn the_base_filter_comes_before_effect_filters() {
        let mut out = card();
        let list = [effect("invert", json!({}))];
        apply_stack(&mut out, &list, frame(), Shape::default(), |b| {
            b.filter(Filter::Brightness(0.0), 1.0)
        });
        near(at(&out, 30, 30), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn a_reveal_masks_last_and_stays_inside_the_box() {
        let glow = effect("glow", json!({}));
        let half = effect("reveal", json!({"p": 50, "mode": "wipe"}));
        let mut out = card();
        apply_stack(&mut out, &[half.clone(), glow.clone()], frame(), Shape::default(), |_| {});
        // The glow is cut off outside the box and past the wipe.
        assert_eq!(at(&out, 18, 40)[3], 0.0);
        assert_eq!(at(&out, 30, 18)[3], 0.0);
        assert_eq!(at(&out, 45, 40)[3], 0.0);
        near(at(&out, 30, 40), ORANGE);
        // Only the last reveal that hides something counts; a finished one does not.
        let done = effect("reveal", json!({"p": 100}));
        let mut out = card();
        let list = [effect("reveal", json!({"p": 0})), half, done];
        apply_stack(&mut out, &list, frame(), Shape::default(), |_| {});
        near(at(&out, 30, 40), ORANGE);
    }

    #[test]
    fn effects_outside_the_port_are_named() {
        let list = [effect("liquify", json!({}))];
        assert_eq!(apply_stack(&mut card(), &list, frame(), Shape::default(), |_| {}), ["liquify"]);
    }
}
