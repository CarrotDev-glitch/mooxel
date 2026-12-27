//! Grading curves, ported from the editor.

/// A curve through control points: monotone cubic, or a periodic cardinal spline for the hue curves.
/// `points` must not be empty; the editor substitutes its default curve before this stage.
#[derive(Debug, Clone)]
pub struct Spline {
    x: Vec<f64>,
    y: Vec<f64>,
    slope: Vec<f64>,
    periodic: bool,
}

impl Spline {
    pub fn new(points: &[[f64; 2]], periodic: bool) -> Result<Self, String> {
        if points.is_empty() || points.iter().flatten().any(|v| !v.is_finite()) {
            return Err("a curve needs finite points".into());
        }
        let mut p = points.to_vec();
        p.sort_by(|a, b| a[0].total_cmp(&b[0]));
        if periodic && p.len() > 1 {
            p = [-1.0, 0.0, 1.0]
                .iter()
                .flat_map(|turn| p.iter().map(move |q| [q[0] + turn, q[1]]))
                .collect();
        }
        let (x, y): (Vec<f64>, Vec<f64>) = p.iter().map(|q| (q[0], q[1])).unzip();
        let n = x.len();
        let mut slope = vec![0.0; n];
        if n > 1 {
            let d: Vec<f64> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i]).max(1e-6)).collect();
            slope[0] = d[0];
            slope[n - 1] = d[n - 2];
            for i in 1..n - 1 {
                slope[i] = if !periodic && d[i - 1] * d[i] <= 0.0 {
                    0.0
                } else {
                    (d[i - 1] + d[i]) / 2.0
                };
            }
            // Fritsch-Carlson limit, so that a monotone set of points gives a monotone curve.
            if !periodic {
                for i in 0..n - 1 {
                    if d[i] == 0.0 {
                        slope[i] = 0.0;
                        slope[i + 1] = 0.0;
                        continue;
                    }
                    let (a, b) = (slope[i] / d[i], slope[i + 1] / d[i]);
                    let s = a * a + b * b;
                    if s > 9.0 {
                        let t = 3.0 / s.sqrt();
                        slope[i] = t * a * d[i];
                        slope[i + 1] = t * b * d[i];
                    }
                }
            }
        }
        Ok(Self { x, y, slope, periodic })
    }

    pub fn eval(&self, x: f64) -> f64 {
        let n = self.x.len();
        if n == 1 {
            return self.y[0];
        }
        let x = if self.periodic {
            x.rem_euclid(1.0)
        } else {
            x.clamp(self.x[0], self.x[n - 1])
        };
        let i = self.x[1..n - 1].partition_point(|&k| k <= x);
        let h = (self.x[i + 1] - self.x[i]).max(1e-6);
        let t = (x - self.x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.y[i]
            + (t3 - 2.0 * t2 + t) * h * self.slope[i]
            + (-2.0 * t3 + 3.0 * t2) * self.y[i + 1]
            + (t3 - t2) * h * self.slope[i + 1]
    }
}

pub const WIDTH: usize = 1024;

/// Control points of the seven curves. An empty list means the default (identity or neutral).
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Curves {
    pub m: Vec<[f64; 2]>,
    pub r: Vec<[f64; 2]>,
    pub g: Vec<[f64; 2]>,
    pub b: Vec<[f64; 2]>,
    pub hh: Vec<[f64; 2]>,
    pub hs: Vec<[f64; 2]>,
    pub ls: Vec<[f64; 2]>,
}

impl Curves {
    /// The lookup table the shader samples: `WIDTH` x 4 RGBA. Row 0 is master then R, G, B; row 1 hue
    /// against hue (signed turns); rows 2 and 3 hue and luma against saturation (multipliers).
    pub fn table(&self) -> Result<Vec<f32>, String> {
        let spline = |p: &[[f64; 2]], periodic: bool| {
            let level = if periodic { [0.5, 0.5] } else { [0.0, 1.0] };
            let default = [[0.0, level[0]], [1.0, level[1]]];
            Spline::new(if p.is_empty() { &default } else { p }, periodic)
        };
        let [m, r, g, b] = [&self.m, &self.r, &self.g, &self.b].map(|p| spline(p, false));
        let [hh, hs, ls] = [&self.hh, &self.hs, &self.ls].map(|p| spline(p, true));
        let (m, r, g, b, hh, hs, ls) = (m?, r?, g?, b?, hh?, hs?, ls?);
        let unit = |v: f64| v.clamp(0.0, 1.0);
        let mut table = vec![0.0f32; WIDTH * 4 * 4];
        for i in 0..WIDTH {
            let x = i as f64 / (WIDTH - 1) as f64;
            let master = unit(m.eval(x));
            let rows = [
                [unit(r.eval(master)), unit(g.eval(master)), unit(b.eval(master))],
                [unit(hh.eval(x)) - 0.5, 0.0, 0.0],
                [unit(hs.eval(x)) * 2.0, 0.0, 0.0],
                [unit(ls.eval(x)) * 2.0, 0.0, 0.0],
            ];
            for (row, rgb) in rows.iter().enumerate() {
                let at = (row * WIDTH + i) * 4;
                table[at..at + 4].copy_from_slice(&[rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, 1.0]);
            }
        }
        Ok(table)
    }
}
