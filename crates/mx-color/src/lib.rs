pub mod cube;
pub mod curves;
pub mod grade;
mod math;
pub mod project;
pub mod spaces;
use math::*;

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Grade {
    pub exp: f64,
    pub con: f64,
    pub sat: f64,
    pub vib: f64,
    pub temp: f64,
    pub tint: f64,
    pub lift: [f64; 3],
    pub gamma: [f64; 3],
    pub gain: [f64; 3],
    pub cv: Option<serde::de::IgnoredAny>,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            exp: 0.0,
            con: 0.0,
            sat: 0.0,
            vib: 0.0,
            temp: 0.0,
            tint: 0.0,
            lift: [0.0; 3],
            gamma: [0.0; 3],
            gain: [0.0; 3],
            cv: None,
        }
    }
}

impl Grade {
    pub fn apply_primaries(&self, rgb: V3) -> V3 {
        let wheels = [self.lift, self.gamma, self.gain];
        let tonal = wheels.iter().any(|w| *w != [0.0; 3]);
        let basic = self.con != 0.0 || self.sat != 0.0 || self.vib != 0.0;
        let balance = self.temp != 0.0 || self.tint != 0.0;
        if !(tonal || basic || balance || self.exp != 0.0) {
            return rgb;
        }
        let ws = rgb2xyz(DWG);
        let luma = [ws[1][0], ws[1][1], ws[1][2]];
        let white = di_enc(1.0);

        let mut lin = mvec(conv(REC709, DWG), rgb.map(g24_dec)).map(|v| v * self.exp.exp2());
        if balance {
            lin = mvec(white_balance(self.temp, self.tint), lin);
        }
        let mut u = lin.map(|v| di_enc(v) / white);

        if tonal {
            let wheel = |w: V3, scale: f64| {
                let h = 0.866_025_4 * w[1];
                [w[0], -0.5 * w[0] + h, -0.5 * w[0] - h].map(|v| v * scale)
            };
            let balanced = |d: V3| d.map(|v| v - dot(d, luma));
            let lift = balanced(wheel(self.lift, 0.2)).map(|v| v + self.lift[2] * 0.25);
            let gd = wheel(self.gain, 0.35).map(|v| 1.0 + v);
            let norm = dot(gd, luma).max(1e-3).recip();
            let gain = gd.map(|v| (v * norm * (1.0 + self.gain[2] * 0.6)).max(0.05));
            let gamma = balanced(wheel(self.gamma, 0.5)).map(|v| (v + self.gamma[2] * 0.8).exp2());

            let y = dot(u, luma);
            let shadow = 1.0 - smooth(0.0, 0.5, y);
            let high = smooth(0.5, 1.0, y);
            let mid = (1.0 - shadow - high).max(0.0);
            u = std::array::from_fn(|i| {
                let v = (u[i] + lift[i] * shadow) * (1.0 + (gain[i] - 1.0) * high);
                if v >= 0.0 {
                    v.powf(1.0 / (1.0 + (gamma[i] - 1.0) * mid))
                } else {
                    v
                }
            });
        }
        if basic {
            let pivot = di_enc(0.18) / white;
            let con = 1.0 + self.con * if self.con >= 0.0 { 1.2 } else { 1.0 };
            u = u.map(|v| (v - pivot) * con + pivot);
            let y = dot(u, luma);
            let spread = u[0].max(u[1]).max(u[2]) - u[0].min(u[1]).min(u[2]);
            let k = (1.0 + self.sat).max(0.0) * (1.0 + self.vib * (1.0 - (spread * 2.0).clamp(0.0, 1.0)));
            u = u.map(|v| y + (v - y) * k);
        }
        let max = di_enc(3e4);
        let lin = u.map(|v| di_dec((v * white).min(max)));
        mvec(conv(DWG, REC709), lin).map(g24_enc)
    }
}
