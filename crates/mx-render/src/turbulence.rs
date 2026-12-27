//! `feTurbulence`, following the reference code in the SVG specification.

const M: i64 = 2147483647;
const A: i64 = 16807;
const Q: i64 = 127773;
const R: i64 = 2836;
const SIZE: usize = 0x100;

pub struct Turbulence {
    lattice: [usize; SIZE + SIZE + 2],
    gradient: Vec<[[f64; 2]; SIZE + SIZE + 2]>,
}

fn next(seed: i64) -> i64 {
    let v = A * (seed % Q) - R * (seed / Q);
    if v <= 0 {
        v + M
    } else {
        v
    }
}

impl Turbulence {
    pub fn new(seed: i64) -> Self {
        let mut seed = if seed <= 0 { -(seed % (M - 1)) + 1 } else { seed.min(M - 1) };
        let mut lattice = [0; SIZE + SIZE + 2];
        let mut gradient = vec![[[0.0; 2]; SIZE + SIZE + 2]; 4];
        for channel in &mut gradient {
            for (i, g) in channel.iter_mut().enumerate().take(SIZE) {
                lattice[i] = i;
                for v in g.iter_mut() {
                    seed = next(seed);
                    *v = ((seed % (SIZE as i64 * 2)) - SIZE as i64) as f64 / SIZE as f64;
                }
                let length = (g[0] * g[0] + g[1] * g[1]).sqrt();
                if length > 0.0 {
                    *g = [g[0] / length, g[1] / length];
                }
            }
        }
        for i in (1..SIZE).rev() {
            seed = next(seed);
            lattice.swap(i, (seed % SIZE as i64) as usize);
        }
        for i in 0..SIZE + 2 {
            lattice[SIZE + i] = lattice[i];
            for channel in &mut gradient {
                channel[SIZE + i] = channel[i];
            }
        }
        Self { lattice, gradient }
    }

    fn noise(&self, channel: usize, x: f64, y: f64) -> f64 {
        let split = |v: f64| {
            let t = v + 4096.0;
            let b = t as i64;
            ((b as usize) & (SIZE - 1), ((b + 1) as usize) & (SIZE - 1), t - b as f64)
        };
        let (bx0, bx1, rx0) = split(x);
        let (by0, by1, ry0) = split(y);
        let (i, j) = (self.lattice[bx0], self.lattice[bx1]);
        let dot = |index: usize, x: f64, y: f64| {
            let g = self.gradient[channel][self.lattice[index]];
            g[0] * x + g[1] * y
        };
        let curve = |t: f64| t * t * (3.0 - 2.0 * t);
        let lerp = |t: f64, a: f64, b: f64| a + t * (b - a);
        let sx = curve(rx0);
        let a = lerp(sx, dot(i + by0, rx0, ry0), dot(j + by0, rx0 - 1.0, ry0));
        let b = lerp(sx, dot(i + by1, rx0, ry0 - 1.0), dot(j + by1, rx0 - 1.0, ry0 - 1.0));
        lerp(curve(ry0), a, b)
    }

    /// Unpremultiplied RGBA at a point in user units.
    pub fn at(&self, x: f64, y: f64, frequency: [f64; 2], octaves: u32, fractal: bool) -> [f32; 4] {
        std::array::from_fn(|channel| {
            let (mut vx, mut vy) = (x * frequency[0], y * frequency[1]);
            let (mut sum, mut ratio) = (0.0, 1.0);
            for _ in 0..octaves.min(8) {
                let n = self.noise(channel, vx, vy);
                sum += if fractal { n } else { n.abs() } / ratio;
                vx *= 2.0;
                vy *= 2.0;
                ratio *= 2.0;
            }
            let v = if fractal { (sum + 1.0) / 2.0 } else { sum };
            v.clamp(0.0, 1.0) as f32
        })
    }
}
