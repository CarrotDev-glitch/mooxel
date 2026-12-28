//! A premultiplied float image and the CSS and SVG filter operations the editor's layer effects are made of.

use crate::style::Filter;
use crate::Frame;

pub type Rgba = [f32; 4];

#[derive(Debug, Clone)]
pub struct Buffer {
    pub width: usize,
    pub height: usize,
    pub data: Vec<Rgba>,
}

pub fn premultiply(c: Rgba) -> Rgba {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

pub fn straight(c: Rgba) -> Rgba {
    if c[3] <= 0.0 {
        [0.0; 4]
    } else {
        [c[0] / c[3], c[1] / c[3], c[2] / c[3], c[3]]
    }
}

fn transposed(data: &[Rgba], width: usize, height: usize) -> Vec<Rgba> {
    (0..width).flat_map(|x| (0..height).map(move |y| data[y * width + x])).collect()
}

/// Convolves every row with `weights`, which has an odd length. The rows are shared out among the cores.
fn blur_rows(data: &mut [Rgba], width: usize, weights: &[f32]) {
    let radius = weights.len() / 2;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let band = (data.len() / width).div_ceil(cores).max(1) * width;
    std::thread::scope(|scope| {
        for rows in data.chunks_mut(band) {
            scope.spawn(move || {
                let mut line = vec![[0.0f32; 4]; width];
                for row in rows.chunks_mut(width) {
                    line.copy_from_slice(row);
                    // A transparent row stays transparent.
                    if line.iter().all(|c| *c == [0.0; 4]) {
                        continue;
                    }
                    for (i, out) in row.iter_mut().enumerate() {
                        let from = i.saturating_sub(radius);
                        let to = (i + radius + 1).min(width);
                        let mut sum = [0.0f32; 4];
                        for (v, w) in line[from..to].iter().zip(&weights[from + radius - i..]) {
                            for c in 0..4 {
                                sum[c] += w * v[c];
                            }
                        }
                        *out = sum;
                    }
                }
            });
        }
    });
}

/// Source over, premultiplied.
pub fn over(top: Rgba, below: Rgba) -> Rgba {
    std::array::from_fn(|i| top[i] + below[i] * (1.0 - top[3]))
}

/// How much of a pixel lies in a rounded box or an ellipse. `p` is measured from the centre of the box.
/// Corners run top left, top right, bottom right, bottom left.
pub fn rounded_coverage(p: [f64; 2], half: [f64; 2], corners: [f64; 4], ellipse: bool) -> f64 {
    if ellipse {
        let q = (p[0] / half[0]).hypot(p[1] / half[1]);
        return (0.5 - (q - 1.0) * half[0].min(half[1])).clamp(0.0, 1.0);
    }
    let corner = match (p[0] < 0.0, p[1] < 0.0) {
        (true, true) => corners[0],
        (false, true) => corners[1],
        (false, false) => corners[2],
        (true, false) => corners[3],
    };
    let d = [0, 1].map(|i| p[i].abs() - half[i] + corner);
    let distance = d[0].max(0.0).hypot(d[1].max(0.0)) + d[0].max(d[1]).min(0.0) - corner;
    (0.5 - distance).clamp(0.0, 1.0)
}

impl Buffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![[0.0; 4]; width * height],
        }
    }

    pub fn from_frame(frame: &Frame) -> Self {
        let data = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| premultiply([p[0], p[1], p[2], p[3]].map(|v| f32::from(v) / 255.0)))
            .collect();
        Self {
            width: frame.width as usize,
            height: frame.height as usize,
            data,
        }
    }

    pub fn to_frame(&self) -> Frame {
        let rgba = self
            .data
            .iter()
            .flat_map(|c| straight(*c).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect();
        Frame {
            width: self.width as u32,
            height: self.height as u32,
            rgba,
        }
    }

    /// Transparent outside.
    pub fn get(&self, x: isize, y: isize) -> Rgba {
        if x < 0 || y < 0 || x >= self.width as isize || y >= self.height as isize {
            [0.0; 4]
        } else {
            self.data[y as usize * self.width + x as usize]
        }
    }

    /// Bilinear sample; `x`, `y` are pixel coordinates with centres at halves.
    pub fn sample(&self, x: f64, y: f64) -> Rgba {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let (a, b, c, d) = (
            self.get(x0, y0),
            self.get(x0 + 1, y0),
            self.get(x0, y0 + 1),
            self.get(x0 + 1, y0 + 1),
        );
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    /// A new image of the same size from `f(x, y)`.
    pub fn generate(&self, f: impl Fn(usize, usize) -> Rgba) -> Self {
        let mut out = Self::new(self.width, self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                out.data[y * self.width + x] = f(x, y);
            }
        }
        out
    }

    /// Changes every pixel, seen unpremultiplied, as `feColorMatrix` and `feComponentTransfer` do.
    pub fn map(&mut self, f: impl Fn(Rgba) -> Rgba) {
        for c in &mut self.data {
            *c = premultiply(f(straight(*c)).map(|v| v.clamp(0.0, 1.0)));
        }
    }

    /// Gaussian blur with standard deviations in pixels. Outside the image is transparent.
    pub fn blur(&mut self, sigma_x: f64, sigma_y: f64) {
        for (sigma, horizontal) in [(sigma_x, true), (sigma_y, false)] {
            if sigma <= 0.05 {
                continue;
            }
            let sigma = sigma.min(300.0);
            let radius = (3.0 * sigma).ceil() as isize;
            if self.data.is_empty() {
                return;
            }
            let mut weights: Vec<f32> = (-radius..=radius)
                .map(|i| (-0.5 * (i * i) as f64 / (sigma * sigma)).exp() as f32)
                .collect();
            let total: f32 = weights.iter().sum();
            weights.iter_mut().for_each(|w| *w /= total);
            // Rows are blurred where they lie. Columns are turned into rows first, which also reads memory in order.
            if horizontal {
                blur_rows(&mut self.data, self.width, &weights);
            } else {
                let mut turned = transposed(&self.data, self.width, self.height);
                blur_rows(&mut turned, self.height, &weights);
                self.data = transposed(&turned, self.height, self.width);
            }
        }
    }

    pub fn drop_shadow(&mut self, dx: f64, dy: f64, sigma: f64, colour: Rgba) {
        let mut shadow = self.generate(|x, y| {
            let a = self.sample(x as f64 + 0.5 - dx, y as f64 + 0.5 - dy)[3];
            premultiply([colour[0], colour[1], colour[2], colour[3] * a])
        });
        shadow.blur(sigma, sigma);
        for (c, s) in self.data.iter_mut().zip(shadow.data) {
            *c = over(*c, s);
        }
    }

    /// `feMorphology` dilate: the maximum of each channel over a square of the given radius.
    pub fn dilate(&mut self, radius: usize) {
        if radius == 0 {
            return;
        }
        for horizontal in [true, false] {
            let source = self.clone();
            *self = source.generate(|x, y| {
                let mut out = [0.0f32; 4];
                for k in -(radius as isize)..=radius as isize {
                    let (dx, dy) = if horizontal { (k, 0) } else { (0, k) };
                    let v = source.get(x as isize + dx, y as isize + dy);
                    out = std::array::from_fn(|i| out[i].max(v[i]));
                }
                out
            });
        }
    }

    /// One function of the CSS `filter` property. Lengths are multiplied by `px`.
    pub fn filter(&mut self, filter: Filter, px: f64) {
        const LUMA: [f32; 3] = [0.213, 0.715, 0.072];
        let matrix = |b: &mut Self, m: [[f32; 3]; 3]| {
            b.map(|c| {
                let v: [f32; 3] = std::array::from_fn(|i| m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2]);
                [v[0], v[1], v[2], c[3]]
            });
        };
        let saturation = |s: f32| -> [[f32; 3]; 3] {
            std::array::from_fn(|i| std::array::from_fn(|j| LUMA[j] * (1.0 - s) + if i == j { s } else { 0.0 }))
        };
        match filter {
            Filter::Blur(r) => self.blur(r * px, r * px),
            Filter::Brightness(v) => {
                let v = v.max(0.0) as f32;
                self.map(|c| [c[0] * v, c[1] * v, c[2] * v, c[3]]);
            }
            Filter::Contrast(v) => {
                let v = v.max(0.0) as f32;
                self.map(|c| std::array::from_fn(|i| if i == 3 { c[3] } else { (c[i] - 0.5) * v + 0.5 }));
            }
            Filter::Saturate(v) => matrix(self, saturation(v.max(0.0) as f32)),
            Filter::Grayscale(v) => {
                let s = 1.0 - v.clamp(0.0, 1.0) as f32;
                let weights = [0.2126, 0.7152, 0.0722];
                matrix(
                    self,
                    std::array::from_fn(|i| std::array::from_fn(|j| weights[j] * (1.0 - s) + if i == j { s } else { 0.0 })),
                );
            }
            Filter::Sepia(v) => {
                let k = v.clamp(0.0, 1.0) as f32;
                let full = [[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]];
                matrix(
                    self,
                    std::array::from_fn(|i| std::array::from_fn(|j| full[i][j] * k + if i == j { 1.0 - k } else { 0.0 })),
                );
            }
            Filter::Invert(v) => {
                let k = v.clamp(0.0, 1.0) as f32;
                self.map(|c| std::array::from_fn(|i| if i == 3 { c[3] } else { c[i] * (1.0 - k) + (1.0 - c[i]) * k }));
            }
            Filter::HueRotate(degrees) => {
                let (s, c) = (degrees as f32).to_radians().sin_cos();
                matrix(
                    self,
                    [
                        [
                            0.213 + c * 0.787 - s * 0.213,
                            0.715 - c * 0.715 - s * 0.715,
                            0.072 - c * 0.072 + s * 0.928,
                        ],
                        [
                            0.213 - c * 0.213 + s * 0.143,
                            0.715 + c * 0.285 + s * 0.140,
                            0.072 - c * 0.072 - s * 0.283,
                        ],
                        [
                            0.213 - c * 0.213 - s * 0.787,
                            0.715 - c * 0.715 + s * 0.715,
                            0.072 + c * 0.928 + s * 0.072,
                        ],
                    ],
                );
            }
        }
    }
}
