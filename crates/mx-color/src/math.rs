pub type V3 = [f64; 3];
pub type M3 = [V3; 3];
pub type Primaries = [[f64; 2]; 4];

pub const D65: [f64; 2] = [0.3127, 0.3290];
pub const REC709: Primaries = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], D65];
pub const DWG: Primaries = [[0.8, 0.313], [0.1682, 0.9877], [0.079, -0.1155], D65];
pub const BRADFORD: M3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn mvec(m: M3, v: V3) -> V3 {
    m.map(|row| dot(row, v))
}

fn transpose(m: M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

pub fn mmul(a: M3, b: M3) -> M3 {
    let t = transpose(b);
    a.map(|row| t.map(|col| dot(row, col)))
}

fn inv(m: M3) -> M3 {
    let cross = |a: V3, b: V3| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let adj = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let det = dot(m[0], adj[0]);
    transpose(adj).map(|r| r.map(|v| v / det))
}

fn xyz([x, y]: [f64; 2]) -> V3 {
    [x / y, 1.0, (1.0 - x - y) / y]
}

pub fn rgb2xyz(p: Primaries) -> M3 {
    let m = transpose([xyz(p[0]), xyz(p[1]), xyz(p[2])]);
    let s = mvec(inv(m), xyz(p[3]));
    m.map(|row| [row[0] * s[0], row[1] * s[1], row[2] * s[2]])
}

/// Chromatic adaptation from XYZ under white `from` to XYZ under white `to`, in the cone space `cat`.
fn adapt(from: [f64; 2], to: [f64; 2], cat: M3) -> M3 {
    let a = mvec(cat, xyz(from));
    let b = mvec(cat, xyz(to));
    let scaled = std::array::from_fn(|i| cat[i].map(|v| v * b[i] / a[i]));
    mmul(inv(cat), scaled)
}

/// Linear RGB in `from` to linear RGB in `to`, white-adapted so that neutrals stay neutral.
pub fn conv_cat(from: Primaries, to: Primaries, cat: M3) -> M3 {
    let same_white = from[3].iter().zip(to[3]).all(|(a, b)| (a - b).abs() < 1e-9);
    let source = if same_white {
        rgb2xyz(from)
    } else {
        mmul(adapt(from[3], to[3], cat), rgb2xyz(from))
    };
    mmul(inv(rgb2xyz(to)), source)
}

pub fn conv(from: Primaries, to: Primaries) -> M3 {
    conv_cat(from, to, BRADFORD)
}

fn planck(t: f64) -> [f64; 2] {
    let t = t.clamp(1667.0, 25000.0);
    let (a, b, c) = (1e3 / t, 1e6 / (t * t), 1e9 / (t * t * t));
    let x = if t < 4000.0 {
        -0.2661239 * c - 0.2343589 * b + 0.8776956 * a + 0.179910
    } else {
        -3.0258469 * c + 2.1070379 * b + 0.2226347 * a + 0.240390
    };
    let (x2, x3) = (x * x, x * x * x);
    let y = if t < 2222.0 {
        -1.1063814 * x3 - 1.34811020 * x2 + 2.18555832 * x - 0.20219683
    } else if t < 4000.0 {
        -0.9549476 * x3 - 1.37418593 * x2 + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x3 - 5.87338670 * x2 + 3.75112997 * x - 0.37001483
    };
    [x, y]
}

fn to_uv([x, y]: [f64; 2]) -> [f64; 2] {
    let d = -2.0 * x + 12.0 * y + 3.0;
    [4.0 * x / d, 6.0 * y / d]
}

fn from_uv([u, v]: [f64; 2]) -> [f64; 2] {
    let d = 2.0 * u - 8.0 * v + 4.0;
    [3.0 * u / d, 2.0 * v / d]
}

/// White balance in a working gamut. `w0` of the gamut is the white at temp = tint = 0.
pub fn white_balance_in(temp: f64, tint: f64, gamut: Primaries, cat: M3) -> M3 {
    let shift = |s: f64, end: f64| 60.7 * s + (end - 60.7) * s * s * s;
    let mired = if temp >= 0.0 { shift(temp, 115.0) } else { -shift(-temp, 200.0) };
    let t = 1e6 / (1e6 / 6504.0 - mired);
    let (a, b) = (planck(6504.0), planck(t));
    let w0 = gamut[3];
    let mut white = [w0[0] + b[0] - a[0], w0[1] + b[1] - a[1]];
    if tint != 0.0 {
        let p = to_uv(planck(t * 0.98));
        let q = to_uv(planck(t * 1.02));
        let (tx, ty) = (q[0] - p[0], q[1] - p[1]);
        let len = tx.hypot(ty);
        let (mut nx, mut ny) = (-ty / len, tx / len);
        if ny < 0.0 {
            (nx, ny) = (-nx, -ny);
        }
        let uv = to_uv(white);
        white = from_uv([uv[0] + nx * tint * 0.02, uv[1] + ny * tint * 0.02]);
    }
    let ws = rgb2xyz(gamut);
    mmul(inv(ws), mmul(adapt(white, w0, cat), ws))
}

pub fn white_balance(temp: f64, tint: f64) -> M3 {
    white_balance_in(temp, tint, DWG, BRADFORD)
}

pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn g24_dec(x: f64) -> f64 {
    x.abs().powf(2.4).copysign(x)
}

pub fn g24_enc(y: f64) -> f64 {
    y.abs().powf(1.0 / 2.4).copysign(y)
}

pub fn di_enc(y: f64) -> f64 {
    if y <= 0.00262409 {
        y * 10.44426855
    } else {
        ((y + 0.0075).log2() + 7.0) * 0.07329248
    }
}

pub fn di_dec(x: f64) -> f64 {
    if x <= 0.02740668 {
        x / 10.44426855
    } else {
        (x / 0.07329248 - 7.0).exp2() - 0.0075
    }
}
