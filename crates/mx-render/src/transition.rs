//! The editor's 102 transitions, ported from `TR` and the transition catalogue. Each is a pure function of
//! progress that returns the layer's opacity, transform, filters, clip and mask.

use crate::style::{Clip, Filter::*, Mask, Shape, Style, Transform::*};

/// Settings of a transition: direction in degrees, intensity, softness, segment count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    pub a: f64,
    pub i: f64,
    pub s: f64,
    pub n: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            a: 180.0,
            i: 0.6,
            s: 0.3,
            n: 8.0,
        }
    }
}

pub const IDS: [&str; 102] = [
    "fade", "dip", "dipw", "blackin", "blackout", "film", "flash", "defocus", "dream", "desat", "sepia", "ghost", "slide-l", "slide-r",
    "slide-u", "push", "spush", "whip", "glide", "slam", "drift", "tilt", "zoom-in", "zoom-out", "punch", "crash", "zblur", "pop",
    "spiral", "rubber", "tunnel", "focus", "wipe", "swipe", "barnh", "barnv", "curtain", "blinds", "slats", "corner", "zigzag", "cross",
    "iris", "irisc", "diamond", "star", "hex", "tri", "lens", "rsq", "burst", "bowtie", "clock", "fan", "pin", "rsoft", "rcorner",
    "dclock", "flipx", "flipy", "cube", "door", "page", "fold", "swing", "tumble", "carousel", "fall", "spin", "whirl", "twist", "roll",
    "pend", "vortex", "blur", "glitch", "rgb", "vhs", "static", "shake", "quake", "strobe", "flicker", "stutter", "jelly", "wave", "burn",
    "leak", "invert", "hue", "overexp", "noir", "neon", "cyan", "bloom", "poster", "haze", "after", "bounce", "unfold", "squeeze",
    "squash",
];

/// The first eleven older entries have their own functions in the editor and do not stop at p = 0.995.
const BUILT_IN: [&str; 11] = [
    "fade", "dip", "slide-l", "slide-r", "slide-u", "zoom-in", "zoom-out", "blur", "spin", "wipe", "glitch",
];

/// `p` is eased progress: time into the clip (incoming, `side` = 1) or time left (outgoing, `side` = -1),
/// divided by the transition length. Apply it only while that time is shorter than the length, as the editor
/// does. Returns `None` for an unknown id.
pub fn style(id: &str, p: f64, side: f64, q: Params) -> Option<Style> {
    if !IDS.contains(&id) {
        return None;
    }
    if !BUILT_IN.contains(&id) && p >= 0.995 {
        return Some(Style::default());
    }
    let s = side;
    let k = 1.0 - p;
    let ff = |p: f64, m: f64| (p * m).min(1.0);
    let g = q.a * (std::f64::consts::PI / 180.0);
    let u = [g.cos(), g.sin()];
    let mvs = |m: f64| Translate(-s * u[0] * k * m, -s * u[1] * k * m);
    let sn = f64::sin;
    let cs = f64::cos;

    let mut y = Style::default();
    // Shorthands for the four fields most entries set.
    macro_rules! set {
        ($($field:ident : $value:expr),* $(,)?) => {{ $( set!(@ $field $value); )* }};
        (@ o $v:expr) => { y.opacity = Some($v) };
        (@ t $v:expr) => { y.transform = $v.to_vec() };
        (@ f $v:expr) => { y.filter = $v.to_vec() };
        (@ c $v:expr) => { y.clip = Some($v) };
        (@ m $v:expr) => { y.mask = Some($v) };
        (@ to $v:expr) => { y.origin = Some($v) };
    }
    let inset = |t: f64, r: f64, b: f64, l: f64| Clip::Inset {
        sides: [t, r, b, l],
        round: 0.0,
    };
    let poly = |v: Vec<[f64; 2]>| Clip::Polygon(v);
    // Points on a circle of radius r (percent) round the centre.
    let pg = |pts: Vec<[f64; 2]>, r: f64| poly(pts.iter().map(|v| [50.0 + v[0] * r, 50.0 + v[1] * r]).collect());
    let ngon = |n: usize, ro: f64, inner: Option<f64>| -> Vec<[f64; 2]> {
        let m = if inner.is_some() { 2 * n } else { n };
        (0..m)
            .map(|i| {
                let a = (ro + i as f64 * 360.0 / m as f64) * (std::f64::consts::PI / 180.0);
                let r = match inner {
                    Some(v) if i % 2 == 1 => v,
                    _ => 1.0,
                };
                [a.cos() * r, a.sin() * r]
            })
            .collect()
    };
    let linear = |angle: f64, stops: &[(f64, f64)]| Mask {
        shape: Shape::Linear(angle),
        stops: stops.to_vec(),
        tile: None,
    };
    let radial = |at: [f64; 2], stops: &[(f64, f64)]| Mask {
        shape: Shape::Radial(at),
        stops: stops.to_vec(),
        tile: None,
    };
    let conic = |from: f64, at: [f64; 2], stops: &[(f64, f64)]| Mask {
        shape: Shape::Conic { from, at, repeat: false },
        stops: stops.to_vec(),
        tile: None,
    };

    match id {
        "fade" => set!(o: p),
        "dip" => set!(f: [Brightness(p)], o: ff(p, 4.0)),
        "dipw" => set!(f: [Brightness(1.0 + k * 9.0)], o: ff(p, 4.0)),
        "blackin" | "blackout" => set!(f: [Brightness(p)]),
        "film" => set!(o: p.powf(1.7), f: [Blur(k * 6.0 * q.s), Saturate(0.5 + 0.5 * p)]),
        "flash" => set!(f: [Brightness(1.0 + k * k * 8.0 * q.i)], o: ff(p, 3.0)),
        "defocus" => set!(f: [Blur(k * 40.0 * q.i)], t: [Scale(1.0 + k * 0.15)], o: ff(p, 1.6)),
        "dream" => set!(f: [Blur(k * 12.0 * q.i), Brightness(1.0 + k * 0.8 * q.i), Saturate(1.0 + k)], o: p),
        "desat" => set!(f: [Grayscale(k)], o: ff(p, 2.5)),
        "sepia" => set!(f: [Sepia(k), Contrast(1.0 + k * 0.3)], o: ff(p, 2.2)),
        "ghost" => set!(o: p * p, t: [Scale(1.0 + s * 0.12 * k * q.i)], f: [Blur(k * 4.0)]),

        "slide-l" => set!(t: [TranslateX(s * (1.0 - p) * 100.0)]),
        "slide-r" => set!(t: [TranslateX(-s * (1.0 - p) * 100.0)]),
        "slide-u" => set!(t: [TranslateY(s * (1.0 - p) * 100.0)]),
        "push" => set!(t: [mvs(100.0)]),
        "spush" => set!(t: [mvs(60.0)], o: p),
        "whip" => set!(t: [mvs(100.0), SkewX(-s * u[0] * k * 30.0 * q.i)], f: [Blur(k * 40.0 * q.i)]),
        "glide" => set!(t: [mvs(35.0)], o: ff(p, 1.8)),
        "slam" => set!(t: [mvs(100.0), Scale(1.0 + k * 0.35)], f: [Blur(k * 6.0)]),
        "drift" => set!(t: [mvs(20.0)], f: [Blur(k * 8.0)], o: p),
        "tilt" => set!(t: [mvs(100.0), Rotate(-s * k * 14.0 * q.i)]),

        "zoom-in" => set!(t: [Scale(if s > 0.0 { 0.6 + 0.4 * p } else { 1.0 + 0.4 * (1.0 - p) })], o: p),
        "zoom-out" => set!(t: [Scale(if s > 0.0 { 1.4 - 0.4 * p } else { 1.0 - 0.4 * (1.0 - p) })], o: p),
        "punch" => set!(t: [Scale(1.0 + k * 3.0 * q.i)], o: ff(p, 3.0)),
        "crash" => set!(t: [Scale(1.0 + k * k * 6.0 * q.i)], f: [Blur(k * 22.0 * q.i)], o: ff(p, 2.5)),
        "zblur" => set!(t: [Scale(1.0 - k * 0.6 * q.i)], f: [Blur(k * 18.0 * q.i)], o: p),
        "pop" => set!(t: [Scale(if p < 0.6 { p / 0.6 * 1.1 } else { 1.1 - 0.1 * (p - 0.6) / 0.4 })], o: ff(p, 4.0)),
        "spiral" => set!(t: [Scale(0.15 + 0.85 * p), Rotate(s * k * 270.0 * q.i)], o: p),
        "rubber" => set!(t: [Scale(1.0 - k * q.i * 0.8 * cs(p * 11.0))], o: ff(p, 5.0)),
        "tunnel" => set!(t: [Scale(1.0 + k * k * k * 10.0 * q.i)], o: p * p),
        "focus" => set!(t: [Scale(1.0 + k * 0.12)], f: [Blur(k * 30.0 * q.i), Brightness(1.0 + k * 0.3)], o: ff(p, 2.0)),

        "wipe" => set!(c: if s > 0.0 { inset(0.0, (1.0 - p) * 100.0, 0.0, 0.0) } else { inset(0.0, 0.0, 0.0, (1.0 - p) * 100.0) }),
        "swipe" => {
            let soft = q.s * 60.0;
            let at = p * (100.0 + soft) - soft;
            set!(m: linear(q.a + 90.0, &[(at, 1.0), (at + soft, 0.0)]));
        }
        "barnh" => set!(c: inset(0.0, k * 50.0, 0.0, k * 50.0)),
        "barnv" => set!(c: inset(k * 50.0, 0.0, k * 50.0, 0.0)),
        "curtain" => {
            let (a, b) = (p * 50.0, 100.0 - p * 50.0);
            set!(m: linear(90.0, &[(a, 1.0), (a, 0.0), (b, 0.0), (b, 1.0)]));
        }
        "blinds" | "slats" => {
            let down = id == "blinds";
            let mut m = linear(if down { 180.0 } else { 90.0 }, &[(p * 100.0, 1.0), (p * 100.0, 0.0)]);
            m.tile = Some(if down { [100.0, 100.0 / q.n] } else { [100.0 / q.n, 100.0] });
            set!(m: m);
        }
        "corner" => set!(c: poly(vec![[0.0, 0.0], [p * 220.0, 0.0], [0.0, p * 220.0]])),
        "zigzag" => {
            let e = p * 112.0;
            let mut v = vec![[0.0, 0.0]];
            v.extend((0..=q.n as usize).map(|i| [e - if i % 2 == 1 { 0.0 } else { 6.0 }, i as f64 / q.n * 100.0]));
            v.push([0.0, 100.0]);
            set!(c: poly(v));
        }
        "cross" => {
            let a = p * 50.0;
            let (l, h) = (50.0 - a, 50.0 + a);
            set!(c: poly(vec![
                [l, 0.0], [h, 0.0], [h, l], [100.0, l], [100.0, h], [h, h],
                [h, 100.0], [l, 100.0], [l, h], [0.0, h], [0.0, l], [l, l],
            ]));
        }

        "iris" => set!(c: Clip::Circle(p * 72.0)),
        "irisc" => {
            let a = (1.0 - p) * 72.0;
            set!(m: radial([50.0, 50.0], &[(a, 0.0), (a + q.s * 25.0, 1.0)]));
        }
        "diamond" => set!(c: pg(vec![[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]], p * 102.0)),
        "star" => set!(c: pg(ngon(5, -90.0, Some(0.42)), p * 190.0)),
        "hex" => set!(c: pg(ngon(6, 0.0, None), p * 105.0)),
        "tri" => set!(c: pg(ngon(3, -90.0, None), p * 215.0)),
        "lens" => set!(c: Clip::Ellipse(p * 92.0, p * 62.0)),
        "rsq" => set!(c: Clip::Inset { sides: [k * 50.0; 4], round: k * 40.0 }),
        "burst" => set!(c: pg(ngon(q.n.round() as usize, -90.0, Some(0.55)), p * 135.0)),
        "bowtie" => {
            let h = p * 50.0;
            let c = h * p;
            set!(c: poly(vec![
                [0.0, 50.0 - h], [50.0, 50.0 - c], [100.0, 50.0 - h],
                [100.0, 50.0 + h], [50.0, 50.0 + c], [0.0, 50.0 + h],
            ]));
        }

        "clock" => set!(m: conic(q.a + 90.0, [50.0, 50.0], &[(p * 360.0, 1.0), (p * 360.0, 0.0)])),
        "fan" => set!(m: conic(270.0, [50.0, 100.0], &[(p * 180.0, 1.0), (p * 180.0, 0.0)])),
        "pin" => {
            let (a, b) = (p * 360.0 / q.n, 360.0 / q.n);
            let shape = Shape::Conic {
                from: 0.0,
                at: [50.0, 50.0],
                repeat: true,
            };
            set!(m: Mask { shape, stops: vec![(0.0, 1.0), (a, 1.0), (a, 0.0), (b, 0.0)], tile: None });
        }
        "rsoft" => {
            let soft = q.s * 60.0;
            let at = p * (72.0 + soft) - soft;
            set!(m: radial([50.0, 50.0], &[(at, 1.0), (at + soft, 0.0)]));
        }
        "rcorner" => {
            let corner = |v: f64| {
                if v < -0.3 {
                    100.0
                } else if v > 0.3 {
                    0.0
                } else {
                    50.0
                }
            };
            let at = p * (145.0 + 15.0) - 15.0;
            set!(m: radial([corner(u[0]), corner(u[1])], &[(at, 1.0), (at + 15.0, 0.0)]));
        }
        "dclock" => {
            let a = p * 180.0;
            set!(m: conic(0.0, [50.0, 50.0], &[
                (a, 1.0), (a, 0.0), (180.0, 0.0), (180.0, 1.0), (180.0 + a, 1.0), (180.0 + a, 0.0),
            ]));
        }

        "flipx" => set!(t: [Perspective(1000.0), RotateX(-s * k * (60.0 + 60.0 * q.i))], o: ff(p, 2.5)),
        "flipy" => set!(t: [Perspective(1000.0), RotateY(-s * k * (60.0 + 60.0 * q.i))], o: ff(p, 2.5)),
        "cube" => set!(t: [Perspective(1200.0), TranslateX(-s * k * 100.0), RotateY(-s * k * 90.0)],
            to: if s > 0.0 { [0.0, 50.0] } else { [100.0, 50.0] }, o: ff(p, 3.0)),
        "door" => set!(t: [Perspective(1000.0), RotateY(s * k * 95.0)], to: [0.0, 50.0], o: ff(p, 3.0)),
        "page" => set!(t: [Perspective(1400.0), RotateY(-s * k * 110.0)], to: [100.0, 50.0],
            f: [Brightness(1.0 - k * 0.5)], o: ff(p, 3.0)),
        "fold" => set!(t: [Perspective(1000.0), RotateX(s * k * 100.0)], to: [50.0, 0.0],
            f: [Brightness(1.0 - k * 0.4)], o: ff(p, 3.0)),
        "swing" => set!(t: [Rotate(-s * k * 60.0 * q.i)], to: [0.0, 0.0], o: ff(p, 2.5)),
        "tumble" => set!(t: [Perspective(900.0), RotateX(-s * k * 180.0 * q.i), RotateZ(s * k * 40.0 * q.i),
            Scale(0.5 + 0.5 * p)], o: ff(p, 2.0)),
        "carousel" => set!(t: [Perspective(1200.0), TranslateX(-s * k * 60.0), TranslateZ(-k * 400.0),
            RotateY(s * k * 50.0)], o: ff(p, 2.5)),
        "fall" => set!(t: [Perspective(1000.0), RotateX(-s * k * 80.0), TranslateY(s * k * 30.0)],
            to: [50.0, 100.0], o: ff(p, 3.0)),

        "spin" => set!(t: [Rotate(-s * (1.0 - p) * 90.0), Scale(0.6 + 0.4 * p)], o: p),
        "whirl" => set!(t: [Rotate(s * k * 360.0 * q.i), Scale(0.3 + 0.7 * p)], f: [Blur(k * 8.0)], o: p),
        "twist" => set!(t: [SkewX(s * k * 50.0 * q.i), Rotate(-s * k * 25.0 * q.i)], f: [Blur(k * 5.0)], o: ff(p, 2.5)),
        "roll" => set!(t: [mvs(100.0), Rotate(-s * (u[0] + u[1]) * k * 360.0)]),
        "pend" => set!(t: [Rotate(s * k * 50.0 * q.i * cs(p * 9.0))], to: [50.0, 0.0], o: ff(p, 3.0)),
        "vortex" => set!(t: [Rotate(s * k * k * 720.0 * q.i), Scale(p)], f: [Blur(k * 10.0)], o: p),

        "blur" => set!(f: [Blur((1.0 - p) * 24.0)], o: ff(p, 2.0)),
        "glitch" => {
            let j = sn(p * 97.0) * cs(p * 41.0) * k;
            let on = k > 0.02 && sn(p * 160.0) > -0.55;
            set!(t: [TranslateX(j * 14.0), SkewX(j * 24.0)],
                f: [HueRotate(j * 220.0), Saturate(1.0 + k * 3.0), Contrast(1.0 + k * 0.8)],
                o: if on { 1.0 } else { 0.15 },
                c: inset(j.abs() * 40.0, 0.0, cs(p * 53.0).abs() * k * 30.0, 0.0));
        }
        "rgb" => set!(f: [HueRotate(k * 180.0 * sn(p * 60.0) * q.i), Saturate(1.0 + k * 4.0 * q.i)],
            t: [TranslateX(sn(p * 80.0) * k * 6.0 * q.i)], o: ff(p, 3.0)),
        "vhs" => set!(t: [TranslateX(sn(p * 120.0) * k * 4.0 * q.i), SkewX(sn(p * 90.0) * k * 14.0 * q.i)],
            f: [Saturate(1.0 + k * 2.0), Contrast(1.0 + k * 0.5), Brightness(1.0 + sn(p * 70.0) * k * 0.4)],
            o: ff(p, 3.0)),
        "static" => set!(f: [Contrast(1.0 + k * 3.0 * q.i), Brightness(1.0 + sn(p * 200.0) * k * 1.2 * q.i),
            Grayscale(k)], o: ff(p, 3.0)),
        "shake" => set!(t: [Translate(sn(p * 70.0) * k * 8.0 * q.i, cs(p * 55.0) * k * 6.0 * q.i)], o: ff(p, 3.0)),
        "quake" => set!(t: [Translate(sn(p * 90.0) * k * 14.0 * q.i, cs(p * 70.0) * k * 10.0 * q.i),
            Rotate(sn(p * 60.0) * k * 10.0 * q.i), Scale(1.0 + k * 0.2)], f: [Blur(k * 3.0)]),
        "strobe" => set!(o: if p > 0.9 || (p * q.n).floor() % 2.0 != 0.0 { 1.0 } else { 0.05 }),
        "flicker" => set!(o: if p > 0.9 || sn(p * 130.0) * sn(p * 47.0) > -0.2 * q.i { ff(p, 2.0) + 0.3 } else { 0.1 }),
        "stutter" => {
            // JavaScript's Math.round rounds halves upwards.
            let r = (p * q.n + 0.5).floor() / q.n;
            set!(t: [TranslateX(-s * (1.0 - r) * 20.0), Scale(1.0 + (1.0 - r) * 0.2)], o: ff(r, 2.0) + 0.2);
        }
        "jelly" => set!(t: [Scale2(1.0 + sn(p * 25.0) * k * 0.35 * q.i, 1.0 - sn(p * 25.0) * k * 0.35 * q.i),
            SkewX(cs(p * 20.0) * k * 12.0 * q.i)], o: ff(p, 4.0)),
        "wave" => set!(t: [SkewY(sn(p * 30.0) * k * 25.0 * q.i), TranslateY(sn(p * 20.0) * k * 8.0)],
            f: [Blur(k * 3.0)], o: ff(p, 3.0)),

        "burn" => set!(f: [Brightness(1.0 + k * 6.0 * q.i), Sepia(k)], o: p.powf(0.5)),
        "leak" => set!(f: [Brightness(1.0 + k * 2.2 * q.i), Saturate(1.0 + k * 3.0), HueRotate(k * 50.0)], o: ff(p, 2.2)),
        "invert" => set!(f: [Invert(if k > 0.15 { k } else { 0.0 })], o: ff(p, 3.0)),
        "hue" => set!(f: [HueRotate(k * 360.0 * q.i), Saturate(1.0 + k)], o: ff(p, 2.5)),
        "overexp" => set!(f: [Brightness(1.0 + k * k * 12.0 * q.i), Contrast(1.0 - k * 0.6)], o: ff(p, 3.0)),
        "noir" => set!(f: [Grayscale(k), Contrast(1.0 + k * 0.8), Brightness(1.0 - k * 0.3)], o: ff(p, 2.0)),
        "neon" => set!(f: [Saturate(1.0 + k * 5.0 * q.i), Contrast(1.0 + k * 0.8), Brightness(1.0 + k * 0.4)], o: ff(p, 2.5)),
        "cyan" => set!(f: [HueRotate(k * 180.0), Saturate(1.0 + k * 2.0), Brightness(1.0 + k * 0.3)], o: ff(p, 3.0)),
        "bloom" => set!(f: [Blur(k * 14.0 * q.i), Brightness(1.0 + k * 1.6 * q.i), Contrast(1.0 - k * 0.3)], o: p),
        "poster" => set!(f: [Contrast(1.0 + k * 4.0 * q.i), Saturate(1.0 + k * 3.0)], o: ff(p, 3.0)),
        "haze" => set!(t: [SkewX(sn(p * 40.0) * k * 6.0 * q.i), ScaleY(1.0 + sn(p * 30.0) * k * 0.06)],
            f: [Blur(k * 5.0), Sepia(k * 0.5), Saturate(1.0 + k)], o: p),
        "after" => set!(f: [Brightness(1.0 + k * 1.4 * q.i), Blur(k * 5.0), HueRotate(-k * 30.0)],
            t: [Scale(1.0 + k * 0.08)], o: ff(p, 2.0)),

        "bounce" => set!(t: [TranslateY(-s * cs(p * std::f64::consts::PI * 3.5).abs() * k * 100.0)], o: ff(p, 6.0)),
        "unfold" => set!(t: [ScaleY(p.max(0.001))], o: ff(p, 3.0)),
        "squeeze" => set!(t: [ScaleX(p.max(0.001))], o: ff(p, 3.0)),
        "squash" => set!(t: [Scale2(1.0 + k * 0.5 * q.i * cs(p * 8.0), 1.0 - k * 0.5 * q.i * cs(p * 8.0))], o: ff(p, 4.0)),
        _ => return None,
    }
    Some(y)
}

/// The easings a transition can use. The editor's default is `out`.
pub fn ease(name: &str, x: f64) -> f64 {
    match name {
        "lin" => x,
        "in" => x * x * x,
        "io" if x < 0.5 => 4.0 * x * x * x,
        "io" => 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0,
        "bounce" => crate::easing::ease("bounce", x).unwrap_or(x),
        _ => 1.0 - (1.0 - x).powi(3),
    }
}
