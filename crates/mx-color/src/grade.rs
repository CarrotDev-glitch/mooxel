//! The editor's whole grade: colour management, primaries, tone and gamut mapping, curves, qualifier, LUT and
//! power window. [`build`] turns settings into shader uniforms, and [`Prepared::apply`] is the CPU twin of
//! `mx-render`'s `grade.wgsl`.

use crate::cube::Lut;
use crate::curves::{Curves, WIDTH};
use crate::math::{self, dot, mmul, mvec, smooth, M3, V3};
use crate::spaces::{Cat, Curve, Gamut, SPACES};
use serde::Deserialize;

fn truthy<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Bool(bool),
        Number(f64),
    }
    Ok(match Flag::deserialize(d)? {
        Flag::Bool(v) => v,
        Flag::Number(v) => v != 0.0,
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Cdl {
    pub s: V3,
    pub o: V3,
    pub p: V3,
    pub sat: f64,
}

impl Default for Cdl {
    fn default() -> Self {
        Self {
            s: [1.0; 3],
            o: [0.0; 3],
            p: [1.0; 3],
            sat: 1.0,
        }
    }
}

/// Secondary selection by hue, saturation and luma, with its adjustment (hue, saturation, level, warmth).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Qualifier {
    #[serde(deserialize_with = "truthy")]
    pub on: bool,
    pub h: V3,
    pub s: V3,
    pub l: V3,
    #[serde(deserialize_with = "truthy")]
    pub inv: bool,
    pub adj: [f64; 4],
}

impl Default for Qualifier {
    fn default() -> Self {
        Self {
            on: true,
            h: [0.0, 40.0, 20.0],
            s: [0.15, 1.0, 0.1],
            l: [0.0, 1.0, 0.1],
            inv: false,
            adj: [0.0; 4],
        }
    }
}

/// Power window: 1 ellipse, 2 rectangle, 3 gradient. Sizes are fractions of the frame height.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Window {
    pub t: u32,
    pub x: f64,
    pub y: f64,
    pub rx: f64,
    pub ry: f64,
    pub rot: f64,
    pub soft: f64,
    #[serde(deserialize_with = "truthy")]
    pub inv: bool,
    pub op: f64,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            t: 1,
            x: 0.5,
            y: 0.5,
            rx: 0.25,
            ry: 0.25,
            rot: 0.0,
            soft: 0.15,
            inv: false,
            op: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Bypass {
    #[serde(deserialize_with = "truthy")]
    pub cm: bool,
    #[serde(deserialize_with = "truthy")]
    pub pri: bool,
    #[serde(deserialize_with = "truthy")]
    pub cur: bool,
    #[serde(deserialize_with = "truthy")]
    pub sec: bool,
    #[serde(deserialize_with = "truthy")]
    pub lut: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LutUse {
    pub id: String,
    pub amt: f64,
}

impl Default for LutUse {
    fn default() -> Self {
        Self {
            id: String::new(),
            amt: 1.0,
        }
    }
}

/// One grade node, with the editor's field names.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "truthy")]
    pub on: bool,
    pub mix: f64,
    pub cs: String,
    pub exp: f64,
    pub con: f64,
    pub pv: f64,
    pub sh: f64,
    pub hl: f64,
    pub sat: f64,
    pub vib: f64,
    pub hue: f64,
    pub lm: f64,
    pub temp: f64,
    pub tint: f64,
    pub xs: f64,
    pub xh: f64,
    pub lift: V3,
    pub gamma: V3,
    pub gain: V3,
    pub off: V3,
    /// 0 wheels, 1 ASC CDL.
    pub pm: u8,
    pub cdl: Cdl,
    pub cv: Curves,
    pub q: Option<Qualifier>,
    pub lut: Option<LutUse>,
    pub win: Option<Window>,
    pub bp: Bypass,
    /// Serial nodes after node 1 (this grade is node 1).
    pub nx: Vec<Settings>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: true,
            mix: 1.0,
            cs: "auto".into(),
            exp: 0.0,
            con: 0.0,
            pv: 0.0,
            sh: 0.0,
            hl: 0.0,
            sat: 0.0,
            vib: 0.0,
            hue: 0.0,
            lm: 1.0,
            temp: 0.0,
            tint: 0.0,
            xs: 0.25,
            xh: 0.75,
            lift: [0.0; 3],
            gamma: [0.0; 3],
            gain: [0.0; 3],
            off: [0.0; 3],
            pm: 0,
            cdl: Cdl::default(),
            cv: Curves::default(),
            q: None,
            lut: None,
            win: None,
            bp: Bypass::default(),
            nx: Vec::new(),
        }
    }
}

/// Project-wide colour management.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Timeline {
    /// `dwg`, `acescct` or `display`.
    pub ws: String,
    /// `rec709` or `srgb`.
    pub out: String,
    pub dcs: String,
    #[serde(deserialize_with = "truthy")]
    pub tm: bool,
    pub tmk: f64,
    #[serde(deserialize_with = "truthy")]
    pub gm: bool,
    pub cat: String,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            ws: "dwg".into(),
            out: "rec709".into(),
            dcs: "auto".into(),
            tm: false,
            tmk: 0.75,
            gm: false,
            cat: "bradford".into(),
        }
    }
}

macro_rules! uniforms {
    ($($name:ident : $size:expr),+ $(,)?) => {
        /// Shader values, named as in the editor. Matrices are row-major.
        #[derive(Debug, Clone)]
        #[allow(non_snake_case)]
        pub struct Uniforms { $(pub $name: [f64; $size]),+ }

        impl Uniforms {
            /// In the order `grade.wgsl` reads them.
            pub fn named(&self) -> Vec<(&'static str, &[f64])> {
                vec![$((stringify!($name), &self.$name[..])),+]
            }
        }
    };
}

uniforms! {
    uIn: 1, uWs: 1, uOut: 1, uTM: 1, uTMk: 1, uGM: 1, uExp: 1, uWh: 1, uPv: 1, uCon: 1, uSat: 1, uVib: 1,
    uMix: 1, uLutN: 1, uSkip: 1, uEmax: 1, uCSat: 1, uWT: 1,
    uMi: 9, uMo: 9, uWB: 9, uHue: 9, uMc: 9,
    uYw: 3, uYo: 3, uOff: 3, uLift: 3, uGain: 3, uGamma: 3, uXo: 3, uDm: 3, uDs: 3, uQH: 3, uQS: 3, uQL: 3,
    uQF: 3, uCS: 3, uCO: 3, uCP: 3,
    uSH: 2, uCR: 2,
    uB: 4, uF: 4, uQA: 4, uWP: 4, uWQ: 4,
}

/// A built grade: uniforms plus the curve and LUT tables the shader reads.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub uniforms: Uniforms,
    /// `WIDTH` x 4 RGBA.
    pub curves: Vec<f32>,
    pub lut: Vec<f32>,
    /// The grade changes nothing.
    pub identity: bool,
}

fn flat(m: M3) -> [f64; 9] {
    std::array::from_fn(|i| m[i / 3][i % 3])
}

/// Rotates chroma about the luma axis, keeping luma.
fn hue_matrix(degrees: f64, w: V3) -> M3 {
    let (s, c) = degrees.to_radians().sin_cos();
    let [kr, kg, kb] = w;
    let columns: [V3; 3] = std::array::from_fn(|i| {
        let [r, g, b]: V3 = std::array::from_fn(|j| f64::from(u8::from(i == j)));
        let y = kr * r + kg * g + kb * b;
        let cb = (b - y) / (2.0 * (1.0 - kb));
        let cr = (r - y) / (2.0 * (1.0 - kr));
        let (cb2, cr2) = (cb * c - cr * s, cb * s + cr * c);
        let r2 = y + 2.0 * (1.0 - kr) * cr2;
        let b2 = y + 2.0 * (1.0 - kb) * cb2;
        [r2, (y - kr * r2 - kb * b2) / kg, b2]
    });
    std::array::from_fn(|row| std::array::from_fn(|col| columns[col][row]))
}

const IDENTITY: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Curve numbers shared with the shader.
const CURVES: [Curve; 15] = [
    Curve::Gamma24,
    Curve::Srgb,
    Curve::SLog3,
    Curve::VLog,
    Curve::LogC3,
    Curve::LogC4,
    Curve::CLog2,
    Curve::CLog3,
    Curve::RedLogFilm,
    Curve::Log3G10,
    Curve::BmdFilm5,
    Curve::DavinciIntermediate,
    Curve::AcesCct,
    Curve::Pq,
    Curve::Hlg,
];

fn curve_index(c: Curve) -> usize {
    CURVES.iter().position(|v| *v == c).unwrap_or(0)
}

/// Builds a grade as the editor does. `lut` is used if the settings ask for one.
pub fn build(g: &Settings, tl: &Timeline, lut: Option<&Lut>) -> Result<Prepared, String> {
    let (ws_gamut, ws_curve, ws_id) = match tl.ws.as_str() {
        "acescct" => (Gamut::Ap1, Some(Curve::AcesCct), 2.0),
        "display" => (Gamut::Rec709, None, 0.0),
        _ => (Gamut::Dwg, Some(Curve::DavinciIntermediate), if tl.ws == "dwg" { 1.0 } else { 0.0 }),
    };
    let out = if tl.out == "srgb" { Curve::Srgb } else { Curve::Gamma24 };
    let cat = if tl.cat == "cat16" { Cat::Cat16 } else { Cat::Bradford };
    let mut id = if g.bp.cm { "auto" } else { g.cs.as_str() };
    if id == "auto" || id.is_empty() {
        id = tl.dcs.as_str();
    }
    let (in_curve, in_gamut) = SPACES.iter().find(|s| s.0 == id).map_or((out, Gamut::Rec709), |s| (s.1, s.2));
    let ws_curve = ws_curve.unwrap_or(out);
    let xyz = math::rgb2xyz(ws_gamut.primaries());
    let yw = xyz[1];
    let yo = math::rgb2xyz(math::REC709)[1];
    let white = ws_curve.encode(1.0);

    let pri = !g.bp.pri;
    let cdl = &g.cdl;
    let neutral_cdl = cdl.s == [1.0; 3] && cdl.o == [0.0; 3] && cdl.p == [1.0; 3] && cdl.sat == 1.0;
    let cdl_on = pri && g.pm == 1 && !neutral_cdl;
    let on = |v: f64| if pri { v } else { 0.0 };
    let (exp, temp, tint) = (on(g.exp), on(g.temp), on(g.tint));
    let lm = g.lm.clamp(0.0, 1.0);
    let wheel = |w: V3| [w[0], -0.5 * w[0] + 0.866_025_4 * w[1], -0.5 * w[0] - 0.866_025_4 * w[1]];
    let (mut off, mut lift, mut gain, mut gamma) = ([0.0; 3], [0.0; 3], [1.0; 3], [1.0; 3]);
    if pri {
        let d = wheel(g.off).map(|v| v * 0.10);
        let dy = dot(d, yw);
        off = d.map(|v| v - lm * dy + g.off[2] * 0.15);
        let d = wheel(g.lift).map(|v| v * 0.20);
        let ly = dot(d, yw);
        lift = d.map(|v| v - lm * ly + g.lift[2] * 0.25);
        let gd = wheel(g.gain).map(|v| 1.0 + v * 0.35);
        let norm = dot(gd, yw).max(1e-3).powf(-lm);
        gain = gd.map(|v| (v * norm * (1.0 + g.gain[2] * 0.6)).max(0.05));
        let d = wheel(g.gamma).map(|v| v * 0.5);
        let my = dot(d, yw);
        gamma = d.map(|v| (v - lm * my + g.gamma[2] * 0.8).exp2());
    }
    let tonal = pri
        && g.pm != 1
        && [g.off, g.lift, g.gain, g.gamma]
            .iter()
            .any(|w| w[0] != 0.0 || w[1] != 0.0 || w[2] != 0.0);
    let con = if !pri {
        1.0
    } else if g.con >= 0.0 {
        1.0 + g.con * 1.2
    } else {
        1.0 + g.con
    };
    let basic = pri && [g.con, g.sat, g.vib, g.sh, g.hl, g.hue].iter().any(|v| *v != 0.0);
    let pivot = if tl.ws == "display" { out.decode(0.435) } else { 0.18 };
    let pivot = ws_curve.encode(pivot * g.pv.exp2()) / white;
    let xs = g.xs.clamp(0.05, 0.6);
    let xh = g.xh.clamp(0.4, 0.95);
    let xw = ((xh.max(xs + 0.02) - xs) / 2.0).clamp(0.01, 0.25);
    let q = g.q.as_ref().filter(|q| q.on && !g.bp.sec);
    let lut_use = g.lut.as_ref().filter(|_| !g.bp.lut);
    let lut = lut.filter(|_| lut_use.is_some());
    let window = g.win.as_ref().filter(|w| w.t != 0);
    let set = |v: &[[f64; 2]]| !v.is_empty();
    let cv = &g.cv;
    let rgb_curves = !g.bp.cur && [&cv.m, &cv.r, &cv.g, &cv.b].iter().any(|v| set(v));
    let hue_curves = !g.bp.cur && [&cv.hh, &cv.hs, &cv.ls].iter().any(|v| set(v));

    let mi = math::conv_cat(in_gamut.primaries(), ws_gamut.primaries(), cat.cone());
    let mo = math::conv_cat(ws_gamut.primaries(), math::REC709, cat.cone());
    let balance = temp != 0.0 || tint != 0.0;
    let wb = if balance {
        math::white_balance_in(temp, tint, ws_gamut.primaries(), cat.cone())
    } else {
        IDENTITY
    };
    let primaries = balance || tonal || basic || cdl_on || exp != 0.0;
    // With no primaries the working space round trip is the identity, so the two matrices fold into one.
    let snap = |v: f64| {
        if v.abs() < 1e-12 {
            0.0
        } else if (v - 1.0).abs() < 1e-12 {
            1.0
        } else {
            v
        }
    };
    let flag = |v: bool| f64::from(u8::from(v));
    let uniforms = Uniforms {
        uIn: [curve_index(in_curve) as f64],
        uWs: [ws_id],
        uOut: [curve_index(out) as f64],
        uTM: [flag(tl.tm)],
        uTMk: [tl.tmk.clamp(0.2, 0.98)],
        uGM: [flag(tl.gm)],
        uExp: [exp.exp2()],
        uWh: [white],
        uPv: [pivot],
        uCon: [con],
        uSat: [on(g.sat)],
        uVib: [on(g.vib)],
        uMix: [g.mix.clamp(0.0, 1.0)],
        uLutN: [lut.map_or(2.0, |l| l.size as f64)],
        uSkip: [flag(!primaries)],
        uEmax: [ws_curve.encode(3e4)],
        uCSat: [cdl.sat],
        uWT: [window.map_or(0.0, |w| f64::from(w.t))],
        uMi: flat(mi),
        uMo: flat(mo),
        uWB: flat(wb),
        uHue: flat(if on(g.hue) != 0.0 { hue_matrix(g.hue, yw) } else { IDENTITY }),
        uMc: flat(mmul(mo, mi)).map(snap),
        uYw: yw,
        uYo: yo,
        uOff: off,
        uLift: lift,
        uGain: gain,
        uGamma: gamma,
        uXo: [xs, xh, xw],
        uDm: lut.map_or([0.0; 3], |l| l.domain_min),
        uDs: lut.map_or([1.0; 3], |l| std::array::from_fn(|i| 1.0 / (l.domain_max[i] - l.domain_min[i]))),
        uQH: q.map_or([0.0; 3], |q| q.h),
        uQS: q.map_or([0.0, 1.0, 0.0], |q| q.s),
        uQL: q.map_or([0.0, 1.0, 0.0], |q| q.l),
        uQF: [flag(q.is_some()), flag(q.is_some_and(|q| q.inv)), 0.0],
        uCS: cdl.s,
        uCO: cdl.o,
        uCP: cdl.p,
        uSH: [on(g.sh), on(g.hl)],
        uCR: [0.0, 0.25],
        uB: [flag(balance), flag(tonal), flag(basic), flag(cdl_on)],
        uF: [
            flag(rgb_curves),
            flag(hue_curves),
            lut.map_or(0.0, |l| if l.dimensions == 1 { 1.0 } else { 2.0 }),
            lut.and(lut_use).map_or(0.0, |u| u.amt.clamp(0.0, 1.0)),
        ],
        uQA: q.map_or([0.0; 4], |q| q.adj),
        uWP: window.map_or([0.5, 0.5, 0.25, 0.25], |w| [w.x, w.y, w.rx, w.ry]),
        uWQ: window.map_or([0.0, 0.15, 0.0, 1.0], |w| [w.rot.to_radians(), w.soft, flag(w.inv), w.op]),
    };
    let featured = primaries || rgb_curves || hue_curves || q.is_some() || lut.is_some() || tl.tm;
    Ok(Prepared {
        uniforms,
        curves: g.cv.table()?,
        lut: lut.map_or_else(|| vec![0.0; 4], |l| l.rgba.clone()),
        identity: !featured && in_curve == out && in_gamut == Gamut::Rec709,
    })
}

fn m3(v: [f64; 9]) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| v[i * 3 + j]))
}

fn max3(v: V3) -> f64 {
    v[0].max(v[1]).max(v[2])
}

fn min3(v: V3) -> f64 {
    v[0].min(v[1]).min(v[2])
}

fn rgb2hsv([r, g, b]: V3) -> V3 {
    let (hi, lo) = (max3([r, g, b]), min3([r, g, b]));
    let d = hi - lo;
    let h = if d <= 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if hi > 0.0 { d / hi } else { 0.0 }, hi]
}

fn hsv2rgb([h, s, v]: V3) -> V3 {
    [1.0, 2.0 / 3.0, 1.0 / 3.0].map(|k| {
        let p = ((h + k).rem_euclid(1.0) * 6.0 - 3.0).abs();
        v * (1.0 + s * ((p - 1.0).clamp(0.0, 1.0) - 1.0))
    })
}

impl Prepared {
    fn curve(&self, value: f64, row: usize, channel: usize) -> f64 {
        let at = value.clamp(0.0, 1.0) * (WIDTH - 1) as f64;
        let i = (at as usize).min(WIDTH - 2);
        let read = |i: usize| f64::from(self.curves[(row * WIDTH + i) * 4 + channel]);
        read(i) + (read(i + 1) - read(i)) * (at - i as f64)
    }

    fn lut(&self, q: V3) -> V3 {
        let u = &self.uniforms;
        let n = u.uLutN[0] as usize;
        let p = q.map(|v| v.clamp(0.0, 1.0) * (n - 1) as f64);
        let b = p.map(|v| (v.floor() as usize).min(n - 2));
        let f: V3 = std::array::from_fn(|i| p[i] - b[i] as f64);
        let read = |at: usize| -> V3 { std::array::from_fn(|c| f64::from(self.lut[at * 4 + c])) };
        if u.uF[2] < 1.5 {
            return std::array::from_fn(|c| read(b[c])[c] + (read(b[c] + 1)[c] - read(b[c])[c]) * f[c]);
        }
        // Tetrahedral interpolation: walk from the near corner to the far one, largest fraction first.
        let mut order = [0, 1, 2];
        order.sort_by(|x, y| f[*y].total_cmp(&f[*x]));
        let lattice = |c: [usize; 3]| read(c[1] * n * n + c[2] * n + c[0]);
        let mut corner = b;
        let mut last = lattice(corner);
        let mut sum = last;
        for axis in order {
            corner[axis] += 1;
            let next = lattice(corner);
            sum = std::array::from_fn(|c| sum[c] + f[axis] * (next[c] - last[c]));
            last = next;
        }
        sum
    }

    fn primaries(&self, mut u: V3) -> V3 {
        let v = &self.uniforms;
        let power = |x: f64, p: f64| if x >= 0.0 { x.powf(p) } else { x };
        if v.uB[3] > 0.5 {
            u = std::array::from_fn(|i| power(u[i] * v.uCS[i] + v.uCO[i], v.uCP[i]));
            let y = dot(u, v.uYw);
            u = u.map(|x| y + (x - y) * v.uCSat[0]);
        }
        if v.uB[1] > 0.5 {
            u = std::array::from_fn(|i| u[i] + v.uOff[i]);
            let y = dot(u, v.uYw);
            let [xs, xh, xw] = v.uXo;
            let low = 1.0 - smooth(xs - xw, xs + xw, y);
            let high = smooth(xh - xw, xh + xw, y);
            let mid = (1.0 - low - high).max(0.0);
            u = std::array::from_fn(|i| {
                let x = (u[i] + v.uLift[i] * low) * (1.0 + (v.uGain[i] - 1.0) * high);
                power(x, 1.0 / (1.0 + (v.uGamma[i] - 1.0) * mid))
            });
        }
        if v.uB[2] > 0.5 {
            u = u.map(|x| (x - v.uPv[0]) * v.uCon[0] + v.uPv[0]);
            let y = dot(u, v.uYw);
            let low = 0.19 * v.uSH[0] * smooth(0.0, 0.3, y) * (1.0 - smooth(0.3, 0.7, y));
            u = u.map(|x| x + low);
            let y = dot(u, v.uYw);
            let high = 0.19 * v.uSH[1] * smooth(0.3, 0.7, y) * (1.0 - smooth(0.7, 1.0, y));
            u = mvec(m3(v.uHue), u.map(|x| x + high));
            let y = dot(u, v.uYw);
            let spread = max3(u) - min3(u);
            let k = (1.0 + v.uSat[0]).max(0.0) * (1.0 + v.uVib[0] * (1.0 - (spread * 2.0).clamp(0.0, 1.0)));
            u = u.map(|x| y + (x - y) * k);
        }
        u
    }

    /// The graded colour and the qualifier's matte.
    fn grade(&self, c: V3) -> (V3, f64) {
        let v = &self.uniforms;
        let curve = |i: f64| CURVES[i as usize];
        let input = c.map(|x| curve(v.uIn[0]).decode(x));
        let out = curve(v.uOut[0]);
        let mut lo = if v.uSkip[0] > 0.5 {
            mvec(m3(v.uMc), input)
        } else {
            let ws = if v.uWs[0] == 1.0 {
                Curve::DavinciIntermediate
            } else if v.uWs[0] == 2.0 {
                Curve::AcesCct
            } else {
                out
            };
            let mut lin = mvec(m3(v.uMi), input).map(|x| x * v.uExp[0]);
            if v.uB[0] > 0.5 {
                lin = mvec(m3(v.uWB), lin);
            }
            let u = self.primaries(lin.map(|x| ws.encode(x) / v.uWh[0]));
            mvec(m3(v.uMo), u.map(|x| ws.decode((x * v.uWh[0]).min(v.uEmax[0]))))
        };
        if v.uTM[0] > 0.5 {
            let (m, k) = (max3(lo), v.uTMk[0]);
            if m > k {
                let f = k + (1.0 - k) * (1.0 - (-(m - k) / (1.0 - k)).exp());
                lo = lo.map(|x| x * f / m);
            }
        }
        if v.uGM[0] > 0.5 {
            let (y, m) = (dot(lo, v.uYo), min3(lo));
            if m < 0.0 && y > 0.0 {
                let k = y / (y - m);
                lo = lo.map(|x| y + (x - y) * k);
            }
        }
        let mut c = lo.map(|x| out.encode(x));
        // Each stage works on the clamped colour and carries what lies outside 0..1 across.
        let clamped = |c: V3| c.map(|x| x.clamp(0.0, 1.0));
        let restore = |new: V3, c: V3| -> V3 { std::array::from_fn(|i| new[i] + c[i] - c[i].clamp(0.0, 1.0)) };
        if v.uF[0] > 0.5 {
            let cc = clamped(c);
            c = restore(std::array::from_fn(|i| self.curve(cc[i], 0, i)), c);
        }
        if v.uF[1] > 0.5 {
            let cc = clamped(c);
            let [h, s, val] = rgb2hsv(cc);
            let turned = (h + self.curve(h, 1, 0)).rem_euclid(1.0);
            let s = (s * self.curve(h, 2, 0) * self.curve(dot(cc, v.uYo), 3, 0)).clamp(0.0, 1.0);
            c = restore(hsv2rgb([turned, s, val]), c);
        }
        let mut matte = 1.0;
        if v.uQF[0] > 0.5 {
            let cc = clamped(c);
            let [h, s, val] = rgb2hsv(cc);
            let range = |x: f64, r: V3| smooth(r[0] - r[2] - 1e-4, r[0] + 1e-4, x) * (1.0 - smooth(r[1] - 1e-4, r[1] + r[2] + 1e-4, x));
            let [centre, width, soft] = v.uQH;
            let d = (h * 360.0 - centre).abs();
            let d = d.min(360.0 - d);
            let hue = 1.0 - smooth(width * 0.5, width * 0.5 + soft.max(0.001), d);
            matte = hue * range(s, v.uQS) * range(dot(cc, v.uYo), v.uQL);
            if v.uQF[1] > 0.5 {
                matte = 1.0 - matte;
            }
            let [turn, sat, level, warm] = v.uQA;
            let adjusted = hsv2rgb([
                (h + turn / 360.0).rem_euclid(1.0),
                (s * (1.0 + sat)).clamp(0.0, 1.0),
                (val * (1.0 + level)).max(0.0),
            ]);
            let tone = [1.0 + 0.3 * warm, 1.0, 1.0 - 0.3 * warm];
            let sc = restore(std::array::from_fn(|i| adjusted[i] * tone[i]), c);
            c = std::array::from_fn(|i| c[i] + (sc[i] - c[i]) * matte);
        }
        if v.uF[2] > 0.5 {
            let cc = clamped(c);
            let q = std::array::from_fn(|i| ((cc[i] - v.uDm[i]) * v.uDs[i]).clamp(0.0, 1.0));
            let mapped = restore(self.lut(q), c);
            c = std::array::from_fn(|i| c[i] + (mapped[i] - c[i]) * v.uF[3]);
        }
        (c, matte)
    }

    /// Grades one straight colour at the centre of the window. The result is not clamped.
    pub fn apply(&self, c: V3) -> V3 {
        let (graded, _) = self.grade(c);
        std::array::from_fn(|i| c[i] + (graded[i] - c[i]) * self.uniforms.uMix[0])
    }
}
