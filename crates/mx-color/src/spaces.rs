//! Colour spaces: transfer curves, primaries and gamut matrices, ported from the editor.
//! Curve constants are copied digit for digit from there.
#![allow(clippy::excessive_precision, clippy::unreadable_literal)]

use crate::math::{self, di_dec, di_enc, g24_dec, g24_enc, Primaries, D65};
pub use crate::math::{M3, V3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gamut {
    Rec709,
    Rec2020,
    SGamut3Cine,
    VGamut,
    Awg3,
    Awg4,
    Cinema,
    Rwg,
    BmdWg5,
    Dwg,
    Ap1,
}

impl Gamut {
    pub fn from_id(id: &str) -> Option<Self> {
        use Gamut::*;
        Some(match id {
            "rec709" => Rec709,
            "rec2020" => Rec2020,
            "sgamut3cine" => SGamut3Cine,
            "vgamut" => VGamut,
            "awg3" => Awg3,
            "awg4" => Awg4,
            "cinema" => Cinema,
            "rwg" => Rwg,
            "bmdwg5" => BmdWg5,
            "dwg" => Dwg,
            "ap1" => Ap1,
            _ => return None,
        })
    }

    pub(crate) fn primaries(self) -> Primaries {
        use Gamut::*;
        let d65 = |r, g, b| [r, g, b, D65];
        match self {
            Rec709 => math::REC709,
            Rec2020 => d65([0.708, 0.292], [0.170, 0.797], [0.131, 0.046]),
            SGamut3Cine => d65([0.766, 0.275], [0.225, 0.800], [0.089, -0.087]),
            VGamut => d65([0.730, 0.280], [0.165, 0.840], [0.100, -0.030]),
            Awg3 => d65([0.6840, 0.3130], [0.2210, 0.8480], [0.0861, -0.1020]),
            Awg4 => d65([0.7347, 0.2653], [0.1424, 0.8576], [0.0991, -0.0308]),
            Cinema => d65([0.74, 0.27], [0.17, 1.14], [0.08, -0.10]),
            Rwg => d65([0.780308, 0.304253], [0.121595, 1.493994], [0.095612, -0.084589]),
            BmdWg5 => [
                [0.7177215, 0.3171181],
                [0.2280410, 0.8615690],
                [0.1005841, -0.0820452],
                [0.3127170, 0.3290312],
            ],
            Dwg => math::DWG,
            Ap1 => [[0.713, 0.293], [0.165, 0.830], [0.128, 0.044], [0.32168, 0.33767]],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cat {
    Bradford,
    Cat16,
}

/// Matrix from linear RGB in one gamut to linear RGB in another, row-major.
pub fn gamut_matrix(from: Gamut, to: Gamut, cat: Cat) -> M3 {
    math::conv_cat(from.primaries(), to.primaries(), cat.cone())
}

impl Cat {
    pub(crate) fn cone(self) -> M3 {
        match self {
            Cat::Bradford => math::BRADFORD,
            Cat::Cat16 => [
                [0.401288, 0.650173, -0.051461],
                [-0.250268, 1.204414, 0.045854],
                [-0.002079, 0.048952, 0.953127],
            ],
        }
    }
}

/// Transfer curves. `decode` takes a code value to linear light, `encode` goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Gamma24,
    Srgb,
    SLog3,
    VLog,
    LogC3,
    LogC4,
    CLog2,
    CLog3,
    RedLogFilm,
    Log3G10,
    BmdFilm5,
    DavinciIntermediate,
    AcesCct,
    Pq,
    Hlg,
}

const LC4_A: f64 = (262144.0 - 16.0) / 117.45;
const LC4_B: f64 = (1023.0 - 95.0) / 1023.0;
const LC4_C: f64 = 95.0 / 1023.0;
const PQ_M1: f64 = 2610.0 / 16384.0;
const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f64 = 3424.0 / 4096.0;
const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;
/// PQ peak relative to diffuse white at 203 nits.
const PQ_W: f64 = 10000.0 / 203.0;
const HLG_A: f64 = 0.17883277;
const HLG_B: f64 = 0.28466892;
const HLG_C: f64 = 0.55991073;

fn logc4_st() -> (f64, f64) {
    let s = (7.0 * std::f64::consts::LN_2 * (7.0 - 14.0 * LC4_C / LC4_B).exp2()) / (LC4_A * LC4_B);
    let t = ((-14.0 * LC4_C / LC4_B + 6.0).exp2() - 64.0) / LC4_A;
    (s, t)
}

/// HLG diffuse white: 75 % signal.
fn hlg_white() -> f64 {
    (((0.75 - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
}

fn pow10(x: f64) -> f64 {
    10f64.powf(x)
}

impl Curve {
    pub fn from_id(id: &str) -> Option<Self> {
        use Curve::*;
        Some(match id {
            "g24" => Gamma24,
            "srgb" => Srgb,
            "slog3" => SLog3,
            "vlog" => VLog,
            "logc3" => LogC3,
            "logc4" => LogC4,
            "clog2" => CLog2,
            "clog3" => CLog3,
            "redlogfilm" => RedLogFilm,
            "log3g10" => Log3G10,
            "bmdfilm5" => BmdFilm5,
            "di" => DavinciIntermediate,
            "acescct" => AcesCct,
            "pq" => Pq,
            "hlg" => Hlg,
            _ => return None,
        })
    }

    pub fn decode(self, x: f64) -> f64 {
        use Curve::*;
        match self {
            Gamma24 => g24_dec(x),
            Srgb => {
                let a = x.abs();
                let r = if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) };
                if x < 0.0 {
                    -r
                } else {
                    r
                }
            }
            SLog3 => {
                if x >= 171.2102946929 / 1023.0 {
                    pow10((x * 1023.0 - 420.0) / 261.5) * 0.19 - 0.01
                } else {
                    (x * 1023.0 - 95.0) * 0.01125 / (171.2102946929 - 95.0)
                }
            }
            VLog => {
                if x >= 0.181 {
                    pow10((x - 0.598206) / 0.241514) - 0.00873
                } else {
                    (x - 0.125) / 5.6
                }
            }
            LogC3 => {
                if x >= 5.367655 * 0.010591 + 0.092809 {
                    (pow10((x - 0.385537) / 0.247190) - 0.052272) / 5.555556
                } else {
                    (x - 0.092809) / 5.367655
                }
            }
            LogC4 => {
                if x >= 0.0 {
                    ((14.0 * (x - LC4_C) / LC4_B + 6.0).exp2() - 64.0) / LC4_A
                } else {
                    let (s, t) = logc4_st();
                    x * s + t
                }
            }
            CLog2 => {
                let (k, s, a) = (0.092864125, 0.24136077, 87.099375);
                let v = if x >= k {
                    (pow10((x - k) / s) - 1.0) / a
                } else {
                    -(pow10((k - x) / s) - 1.0) / a
                };
                0.9 * v
            }
            CLog3 => {
                let (n, s, a) = (0.12783901, 0.36726845, 14.98325);
                let v = if x < 0.097465473 {
                    -(pow10((n - x) / s) - 1.0) / a
                } else if x <= 0.15277891 {
                    (x - 0.12512219) / 1.9754798
                } else {
                    (pow10((x - 0.12240537) / s) - 1.0) / a
                };
                0.9 * v
            }
            RedLogFilm => {
                let bo = pow10((95.0 - 685.0) * 0.002 / 0.6);
                (pow10((x * 1023.0 - 685.0) * 0.002 / 0.6) - bo) / (1.0 - bo)
            }
            Log3G10 => {
                if x < 0.0 {
                    x / 15.1927 - 0.01
                } else {
                    (pow10(x / 0.224282) - 1.0) / 155.975327 - 0.01
                }
            }
            BmdFilm5 => {
                let (d, e) = (8.283611086999265, 0.09246575342465753);
                if x < d * 0.005 + e {
                    (x - e) / d
                } else {
                    ((x - 0.5300133039991964) / 0.08692876065491224).exp() - 0.005494072432257808
                }
            }
            DavinciIntermediate => di_dec(x),
            AcesCct => {
                if x <= 0.155251141552511 {
                    (x - 0.0729055341958355) / 10.5402377416545
                } else {
                    (x * 17.52 - 9.72).exp2()
                }
            }
            Pq => {
                let p = x.max(0.0).powf(1.0 / PQ_M2);
                let n = (p - PQ_C1).max(0.0);
                (n / (PQ_C2 - PQ_C3 * p)).powf(1.0 / PQ_M1) * PQ_W
            }
            Hlg => {
                let v = x.max(0.0);
                let e = if v <= 0.5 {
                    v * v / 3.0
                } else {
                    (((v - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
                };
                e / hlg_white()
            }
        }
    }

    pub fn encode(self, y: f64) -> f64 {
        use Curve::*;
        match self {
            Gamma24 => g24_enc(y),
            Srgb => {
                let a = y.abs();
                let r = if a <= 0.0031308 {
                    a * 12.92
                } else {
                    1.055 * a.powf(1.0 / 2.4) - 0.055
                };
                if y < 0.0 {
                    -r
                } else {
                    r
                }
            }
            SLog3 => {
                if y >= 0.01125 {
                    (420.0 + ((y + 0.01) / 0.19).log10() * 261.5) / 1023.0
                } else {
                    (y * (171.2102946929 - 95.0) / 0.01125 + 95.0) / 1023.0
                }
            }
            VLog => {
                if y >= 0.01 {
                    0.241514 * (y + 0.00873).log10() + 0.598206
                } else {
                    5.6 * y + 0.125
                }
            }
            LogC3 => {
                if y > 0.010591 {
                    0.247190 * (5.555556 * y + 0.052272).log10() + 0.385537
                } else {
                    5.367655 * y + 0.092809
                }
            }
            LogC4 => {
                let (s, t) = logc4_st();
                if y >= t {
                    ((LC4_A * y + 64.0).log2() - 6.0) / 14.0 * LC4_B + LC4_C
                } else {
                    (y - t) / s
                }
            }
            CLog2 => {
                let (k, s, a) = (0.092864125, 0.24136077, 87.099375);
                let v = y / 0.9;
                if v >= 0.0 {
                    s * (a * v + 1.0).log10() + k
                } else {
                    -s * (1.0 - a * v).log10() + k
                }
            }
            CLog3 => {
                let (n, s, a) = (0.12783901, 0.36726845, 14.98325);
                let (lo, ls) = (0.12512219, 1.9754798);
                let v = y / 0.9;
                if v < (0.097465473 - lo) / ls {
                    n - s * (1.0 - a * v).log10()
                } else if v <= (0.15277891 - lo) / ls {
                    v * ls + lo
                } else {
                    s * (a * v + 1.0).log10() + 0.12240537
                }
            }
            RedLogFilm => {
                let bo = pow10((95.0 - 685.0) * 0.002 / 0.6);
                (685.0 + (y * (1.0 - bo) + bo).max(1e-12).log10() * 0.6 / 0.002) / 1023.0
            }
            Log3G10 => {
                let v = y + 0.01;
                if v < 0.0 {
                    v * 15.1927
                } else {
                    0.224282 * (v * 155.975327 + 1.0).log10()
                }
            }
            BmdFilm5 => {
                if y < 0.005 {
                    y * 8.283611086999265 + 0.09246575342465753
                } else {
                    0.08692876065491224 * (y + 0.005494072432257808).ln() + 0.5300133039991964
                }
            }
            DavinciIntermediate => di_enc(y),
            AcesCct => {
                if y <= 0.0078125 {
                    10.5402377416545 * y + 0.0729055341958355
                } else {
                    (y.log2() + 9.72) / 17.52
                }
            }
            Pq => {
                let v = (y.max(0.0) / PQ_W).powf(PQ_M1);
                ((PQ_C1 + PQ_C2 * v) / (1.0 + PQ_C3 * v)).powf(PQ_M2)
            }
            Hlg => {
                let e = y.max(0.0) * hlg_white();
                if e <= 1.0 / 12.0 {
                    (3.0 * e).sqrt()
                } else {
                    HLG_A * (12.0 * e - HLG_B).ln() + HLG_C
                }
            }
        }
    }
}

/// Input colour spaces offered by the editor: id, curve and gamut.
pub const SPACES: [(&str, Curve, Gamut); 16] = [
    ("rec709", Curve::Gamma24, Gamut::Rec709),
    ("srgb", Curve::Srgb, Gamut::Rec709),
    ("rec2020", Curve::Gamma24, Gamut::Rec2020),
    ("slog3", Curve::SLog3, Gamut::SGamut3Cine),
    ("vlog", Curve::VLog, Gamut::VGamut),
    ("logc3", Curve::LogC3, Gamut::Awg3),
    ("logc4", Curve::LogC4, Gamut::Awg4),
    ("clog2", Curve::CLog2, Gamut::Cinema),
    ("clog3", Curve::CLog3, Gamut::Cinema),
    ("redlogfilm", Curve::RedLogFilm, Gamut::Rec709),
    ("log3g10", Curve::Log3G10, Gamut::Rwg),
    ("bmdfilm5", Curve::BmdFilm5, Gamut::BmdWg5),
    ("di", Curve::DavinciIntermediate, Gamut::Dwg),
    ("acescct", Curve::AcesCct, Gamut::Ap1),
    ("rec2100pq", Curve::Pq, Gamut::Rec2020),
    ("rec2100hlg", Curve::Hlg, Gamut::Rec2020),
];
