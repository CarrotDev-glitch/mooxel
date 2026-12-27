//! Draws a styled layer and stacks layers with blend modes. Frames hold straight (not premultiplied) alpha.

use crate::style::{Clip, Filter, Shape, Style, Transform};
use crate::{Frame, Gpu};

type M4 = [[f64; 4]; 4];

fn identity() -> M4 {
    std::array::from_fn(|i| std::array::from_fn(|j| f64::from(u8::from(i == j))))
}

fn mul(a: M4, b: M4) -> M4 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}

fn translation(x: f64, y: f64, z: f64) -> M4 {
    let mut m = identity();
    (m[0][3], m[1][3], m[2][3]) = (x, y, z);
    m
}

/// The CSS matrix of one transform function. `%` refers to the layer, `px` is multiplied by `px`.
fn matrix(t: Transform, w: f64, h: f64, px: f64) -> M4 {
    use Transform as T;
    let mut m = identity();
    let mut rotate = |i: usize, j: usize, degrees: f64| {
        let (s, c) = degrees.to_radians().sin_cos();
        (m[i][i], m[i][j], m[j][i], m[j][j]) = (c, -s, s, c);
    };
    match t {
        T::Rotate(a) | T::RotateZ(a) => rotate(0, 1, a),
        T::RotateX(a) => rotate(1, 2, a),
        T::RotateY(a) => rotate(2, 0, a),
        T::Perspective(d) => m[3][2] = -1.0 / (d * px).max(1.0),
        T::Translate(x, y) => return translation(x / 100.0 * w, y / 100.0 * h, 0.0),
        T::TranslateX(x) => return translation(x / 100.0 * w, 0.0, 0.0),
        T::TranslateY(y) => return translation(0.0, y / 100.0 * h, 0.0),
        T::TranslateZ(z) => return translation(0.0, 0.0, z * px),
        T::SkewX(a) => m[0][1] = a.to_radians().tan(),
        T::SkewY(a) => m[1][0] = a.to_radians().tan(),
        T::Scale(s) => (m[0][0], m[1][1]) = (s, s),
        T::Scale2(x, y) => (m[0][0], m[1][1]) = (x, y),
        T::ScaleX(x) => m[0][0] = x,
        T::ScaleY(y) => m[1][1] = y,
    }
    m
}

/// Output pixel to layer pixel, or `None` if the layer is seen exactly edge-on.
fn inverse_homography(style: &Style, w: f64, h: f64, px: f64) -> Option<[f64; 9]> {
    let [ox, oy] = style.origin.unwrap_or([50.0, 50.0]);
    let (ox, oy) = (ox / 100.0 * w, oy / 100.0 * h);
    let mut m = translation(ox, oy, 0.0);
    for t in &style.transform {
        m = mul(m, matrix(*t, w, h, px));
    }
    m = mul(m, translation(-ox, -oy, 0.0));
    // The layer is the plane z = 0, so the z row and column drop out.
    let [a, b, c, d, e, f, g, i, j] = [m[0][0], m[0][1], m[0][3], m[1][0], m[1][1], m[1][3], m[3][0], m[3][1], m[3][3]];
    let adj = [
        e * j - f * i,
        c * i - b * j,
        b * f - c * e,
        f * g - d * j,
        a * j - c * g,
        c * d - a * f,
        d * i - e * g,
        b * g - a * i,
        a * e - b * d,
    ];
    let det = a * adj[0] + b * adj[3] + c * adj[6];
    (det.abs() > 1e-9).then(|| adj.map(|v| v / det))
}

/// Shader parameters for `layer.wgsl`. `w` and `h` are the box size, `inset` where the box starts in the source.
fn parameters(style: &Style, inverse: [f64; 9], w: f64, h: f64, inset: [f64; 2]) -> Vec<f32> {
    let mut p = [0.0f64; 30];
    p[..9].copy_from_slice(&inverse);
    p[9] = style.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
    (p[10], p[11], p[12], p[29]) = (w, h, inset[0], inset[1]);
    let mut points = Vec::new();
    match &style.clip {
        None => {}
        Some(Clip::Inset {
            sides: [t, r, b, l],
            round,
        }) => {
            let [x0, y0, x1, y1] = [l / 100.0 * w, t / 100.0 * h, w - r / 100.0 * w, h - b / 100.0 * h];
            // As in CSS, a percentage radius is of the box, each way, and radii that do not fit shrink together.
            let (rx, ry) = (round / 100.0 * w, round / 100.0 * h);
            let fit = ((x1 - x0) / (2.0 * rx)).min((y1 - y0) / (2.0 * ry)).clamp(0.0, 1.0);
            let fit = if rx > 0.0 && ry > 0.0 { fit } else { 0.0 };
            p[13] = 1.0;
            p[14..20].copy_from_slice(&[x0, y0, x1, y1, rx * fit, ry * fit]);
        }
        Some(Clip::Circle(r)) => {
            let r = r / 100.0 * w.hypot(h) / std::f64::consts::SQRT_2;
            p[13] = 2.0;
            p[14..18].copy_from_slice(&[w / 2.0, h / 2.0, r, r]);
        }
        Some(Clip::Ellipse(x, y)) => {
            p[13] = 2.0;
            p[14..18].copy_from_slice(&[w / 2.0, h / 2.0, x / 100.0 * w, y / 100.0 * h]);
        }
        Some(Clip::Polygon(v)) => {
            p[13] = 3.0;
            p[19] = v.len() as f64;
            points = v.iter().flat_map(|q| [q[0] / 100.0 * w, q[1] / 100.0 * h]).collect();
        }
    }
    let mut stops = Vec::new();
    (p[26], p[27]) = (w, h);
    if let Some(mask) = &style.mask {
        let [tw, th] = mask.tile.map_or([w, h], |[x, y]| [x / 100.0 * w, y / 100.0 * h]);
        (p[26], p[27]) = (tw, th);
        let mut full = 100.0;
        match mask.shape {
            Shape::Linear(angle) => {
                let (s, c) = angle.to_radians().sin_cos();
                p[20] = 1.0;
                p[21..24].copy_from_slice(&[s, -c, (tw * s).abs() + (th * c).abs()]);
            }
            Shape::Radial([x, y]) => {
                let (cx, cy) = (x / 100.0 * tw, y / 100.0 * th);
                p[20] = 2.0;
                p[21..24].copy_from_slice(&[cx, cy, cx.max(tw - cx).hypot(cy.max(th - cy))]);
            }
            Shape::Conic { from, at: [x, y], repeat } => {
                full = 360.0;
                let period = mask.stops.last().map_or(360.0, |s| s.0) / 360.0;
                p[20] = if repeat { 4.0 } else { 3.0 };
                p[21..25].copy_from_slice(&[x / 100.0 * tw, y / 100.0 * th, from / 360.0, period]);
            }
        }
        // CSS raises a stop that lies before an earlier one up to it.
        let mut last = f64::NEG_INFINITY;
        for (at, alpha) in &mask.stops {
            last = last.max(at / full);
            stops.extend([last, *alpha]);
        }
    }
    p[28] = (stops.len() / 2) as f64;
    p.iter().chain(&stops).chain(&points).map(|v| *v as f32).collect()
}

/// Where a box is: its size, its top left corner inside the source frame, and on the output. In pixels.
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub size: [f64; 2],
    pub inset: [f64; 2],
    pub at: [f64; 2],
}

/// One entry of a layer stack, bottom first. The frame has the size of the canvas.
pub struct Layer<'a> {
    pub frame: &'a Frame,
    pub style: Style,
    /// A name from `blend::MODES`.
    pub blend: &'a str,
    /// Coverage per pixel, from masks or a track matte.
    pub matte: Option<&'a [f32]>,
}

impl<'a> Layer<'a> {
    pub fn new(frame: &'a Frame) -> Self {
        Self {
            frame,
            style: Style::default(),
            blend: "normal",
            matte: None,
        }
    }
}

impl Gpu {
    /// Applies filters, clip, mask, opacity and transform, in the order CSS applies them.
    /// `px` is the number of output pixels in one CSS pixel.
    pub fn style_layer(&self, frame: &Frame, style: &Style, px: f64) -> Result<Frame, String> {
        let place = Placement {
            size: [f64::from(frame.width), f64::from(frame.height)],
            inset: [0.0; 2],
            at: [0.0; 2],
        };
        self.place(frame, style, px, place, (frame.width, frame.height))
    }

    /// Like [`Gpu::style_layer`], for a box that sits somewhere on a larger canvas.
    pub fn place(&self, frame: &Frame, style: &Style, px: f64, place: Placement, out: (u32, u32)) -> Result<Frame, String> {
        let mut current = None::<Frame>;
        let mut inset = place.inset;
        let mut colour: Vec<f32> = Vec::new();
        let flush = |current: &mut Option<Frame>, colour: &mut Vec<f32>| -> Result<(), String> {
            if colour.is_empty() {
                return Ok(());
            }
            let input = current.as_ref().unwrap_or(frame);
            let mut p = vec![(colour.len() / 2) as f32];
            p.append(colour);
            *current = Some(self.pass(include_str!("filter.wgsl"), input.width, input.height, &[input], &[&p])?);
            Ok(())
        };
        for f in &style.filter {
            let (kind, amount) = match *f {
                Filter::Blur(r) => {
                    if r * px > 0.05 {
                        flush(&mut current, &mut colour)?;
                        let input = current.as_ref().unwrap_or(frame);
                        let (blurred, added) = self.gaussian_padded(input, r * px)?;
                        inset = inset.map(|v| v + f64::from(added));
                        current = Some(blurred);
                    }
                    continue;
                }
                Filter::Brightness(v) => (0.0, v.max(0.0)),
                Filter::Contrast(v) => (1.0, v.max(0.0)),
                Filter::Saturate(v) => (2.0, v.max(0.0)),
                Filter::Grayscale(v) => (3.0, v.max(0.0)),
                Filter::Sepia(v) => (4.0, v.max(0.0)),
                Filter::Invert(v) => (5.0, v.max(0.0)),
                Filter::HueRotate(v) => (6.0, v),
            };
            colour.extend([kind, amount as f32]);
        }
        flush(&mut current, &mut colour)?;
        let source = current.as_ref().unwrap_or(frame);
        let [w, h] = place.size;
        match inverse_homography(style, w, h, px) {
            Some(mut inverse) => {
                // Canvas pixel to box pixel: move by the box position first.
                let [x, y] = place.at;
                for row in inverse.chunks_mut(3) {
                    row[2] -= row[0] * x + row[1] * y;
                }
                let p = parameters(style, inverse, w, h, inset);
                self.pass(include_str!("layer.wgsl"), out.0, out.1, &[source], &[&p])
            }
            None => Ok(Frame {
                width: out.0,
                height: out.1,
                rgba: vec![0; (out.0 * out.1 * 4) as usize],
            }),
        }
    }

    /// Stacks layers, bottom first, over a background colour.
    pub fn composite(&self, width: u32, height: u32, background: [u8; 4], layers: &[Layer], px: f64) -> Result<Frame, String> {
        let pixels = width as usize * height as usize;
        let mut canvas = Frame {
            width,
            height,
            rgba: background.repeat(pixels),
        };
        for layer in layers {
            if (layer.frame.width, layer.frame.height) != (width, height) {
                return Err("layer and canvas sizes differ".into());
            }
            let mut drawn = self.style_layer(layer.frame, &layer.style, px)?;
            if let Some(matte) = layer.matte {
                if matte.len() != pixels {
                    return Err("matte and canvas sizes differ".into());
                }
                for (rgba, m) in drawn.rgba.chunks_mut(4).zip(matte) {
                    rgba[3] = (f32::from(rgba[3]) * m.clamp(0.0, 1.0)).round() as u8;
                }
            }
            let mixed = self.blend(layer.blend, &canvas, &drawn)?;
            canvas = self.pass(include_str!("unpremultiply.wgsl"), width, height, &[&mixed], &[&[1.0]])?;
        }
        Ok(canvas)
    }
}
