//! Draws a styled layer and stacks layers with blend modes. Frames hold straight (not premultiplied) alpha.

use crate::pass::Image;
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

struct Prepared {
    source: Image,
    /// Where the box starts inside `source`.
    inset: [f64; 2],
    /// Canvas pixel to box pixel.
    inverse: [f64; 9],
    values: Vec<f32>,
}

/// The canvas pixels `source` can reach: left, top, width, height. The whole canvas if the box crosses the
/// horizon of its perspective.
fn area(m: [f64; 9], source: &Image, inset: [f64; 2], canvas: (u32, u32)) -> [u32; 4] {
    let whole = [0, 0, canvas.0, canvas.1];
    // Box pixel to canvas pixel: the adjugate, which is the inverse up to a scale the division removes.
    let [a, b, c, d, e, f, g, h, i] = m;
    let to = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    // One source pixel more each way, for bilinear sampling and edge smoothing.
    let xs = [-inset[0] - 1.0, f64::from(source.width) - inset[0] + 1.0];
    let ys = [-inset[1] - 1.0, f64::from(source.height) - inset[1] + 1.0];
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut side = 0.0;
    for (x, y) in [(xs[0], ys[0]), (xs[1], ys[0]), (xs[0], ys[1]), (xs[1], ys[1])] {
        let w = to[6] * x + to[7] * y + to[8];
        if w.abs() < 1e-9 || w * side < 0.0 {
            return whole;
        }
        side = w;
        let at = [(to[0] * x + to[1] * y + to[2]) / w, (to[3] * x + to[4] * y + to[5]) / w];
        for k in 0..2 {
            low[k] = low[k].min(at[k]);
            high[k] = high[k].max(at[k]);
        }
    }
    let size = [canvas.0, canvas.1];
    let from = [0, 1].map(|k| (low[k].floor() - 1.0).clamp(0.0, f64::from(size[k])) as u32);
    let until = [0, 1].map(|k| (high[k].ceil() + 1.0).clamp(0.0, f64::from(size[k])) as u32);
    [from[0], from[1], until[0].saturating_sub(from[0]), until[1].saturating_sub(from[1])]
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

/// One colour filter as `filter.wgsl` reads it: kind and amount.
fn step(filter: Filter) -> [f32; 2] {
    let (kind, amount) = match filter {
        Filter::Brightness(v) => (0.0, v.max(0.0)),
        Filter::Contrast(v) => (1.0, v.max(0.0)),
        Filter::Saturate(v) => (2.0, v.max(0.0)),
        Filter::Grayscale(v) => (3.0, v.max(0.0)),
        Filter::Sepia(v) => (4.0, v.max(0.0)),
        Filter::Invert(v) => (5.0, v.max(0.0)),
        Filter::HueRotate(v) => (6.0, v),
        // Not a colour filter: callers deal with it.
        Filter::Blur(_) => (0.0, 1.0),
    };
    [kind, amount as f32]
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
        self.download(&self.place_image(&self.upload(frame)?, style, px, place, out)?)
    }

    pub(crate) fn place_image(&self, image: &Image, style: &Style, px: f64, place: Placement, out: (u32, u32)) -> Result<Image, String> {
        match self.prepare(image, style, px, place)? {
            Some(p) => self.run(include_str!("layer.wgsl"), out.0, out.1, &[&p.source], &[&p.values]),
            None => self.cleared(out.0, out.1, [0; 4]),
        }
    }

    /// [`Gpu::place_image`] straight onto an opaque `canvas` in normal mode, shading only where the layer is.
    pub(crate) fn place_over(&self, image: &Image, style: &Style, px: f64, place: Placement, canvas: &Image) -> Result<(), String> {
        let Some(p) = self.prepare(image, style, px, place)? else {
            return Ok(());
        };
        let area = area(p.inverse, &p.source, p.inset, (canvas.width, canvas.height));
        self.run_over(include_str!("layer.wgsl"), canvas, area, &p.source, &p.values)
    }

    /// CSS filters in order, keeping the picture's size: a blur fades out at its edges, so a caller that wants it to
    /// spread allows room beforehand.
    pub(crate) fn filters_within(&self, image: &Image, filters: &[Filter], px: f64) -> Result<Image, String> {
        let mut current = image.clone();
        let mut colour: Vec<f32> = Vec::new();
        let flush = |current: &mut Image, colour: &mut Vec<f32>| -> Result<(), String> {
            if colour.is_empty() {
                return Ok(());
            }
            let mut p = vec![(colour.len() / 2) as f32];
            p.append(colour);
            *current = self.run(include_str!("filter.wgsl"), current.width, current.height, &[current], &[&p])?;
            Ok(())
        };
        for f in filters {
            if let Filter::Blur(r) = *f {
                if r * px > 0.05 {
                    flush(&mut current, &mut colour)?;
                    current = self.blur_within(&current, r * px)?;
                }
            } else {
                colour.extend(step(*f));
            }
        }
        flush(&mut current, &mut colour)?;
        Ok(current)
    }

    /// Runs the filters and works out what `layer.wgsl` needs. `None` if the box cannot be seen.
    fn prepare(&self, image: &Image, style: &Style, px: f64, place: Placement) -> Result<Option<Prepared>, String> {
        let mut current = image.clone();
        let mut inset = place.inset;
        let mut colour: Vec<f32> = Vec::new();
        let flush = |current: &mut Image, colour: &mut Vec<f32>| -> Result<(), String> {
            if colour.is_empty() {
                return Ok(());
            }
            let mut p = vec![(colour.len() / 2) as f32];
            p.append(colour);
            *current = self.run(include_str!("filter.wgsl"), current.width, current.height, &[current], &[&p])?;
            Ok(())
        };
        for f in &style.filter {
            if let Filter::Blur(r) = *f {
                if r * px > 0.05 {
                    flush(&mut current, &mut colour)?;
                    let (blurred, added) = self.gaussian_padded(&current, r * px)?;
                    inset = inset.map(|v| v + f64::from(added));
                    current = blurred;
                }
            } else {
                colour.extend(step(*f));
            }
        }
        flush(&mut current, &mut colour)?;
        let [w, h] = place.size;
        let Some(mut inverse) = inverse_homography(style, w, h, px) else {
            return Ok(None);
        };
        // Canvas pixel to box pixel: move by the box position first.
        let [x, y] = place.at;
        for row in inverse.chunks_mut(3) {
            row[2] -= row[0] * x + row[1] * y;
        }
        let values = parameters(style, inverse, w, h, inset);
        Ok(Some(Prepared {
            source: current,
            inset,
            inverse,
            values,
        }))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Transform;

    /// Drawing straight onto the canvas must give what placing, blending and unpremultiplying give.
    #[test]
    fn drawing_over_matches_the_blend_pass() -> Result<(), String> {
        let gpu = Gpu::new()?;
        let (w, h) = (96, 64);
        let rgba = (0..24 * 16)
            .flat_map(|i| [(i * 7 % 256) as u8, (i * 3 % 256) as u8, 200, (i % 256) as u8])
            .collect();
        let source = gpu.upload(&Frame {
            width: 24,
            height: 16,
            rgba,
        })?;
        let turned = |a: f64| vec![Transform::Rotate(a)];
        // Inside, rotated, hanging off each side, entirely outside, and behind a perspective.
        let cases = [
            ([8.0, 8.0], Vec::new(), 1.0),
            ([30.5, 20.25], turned(33.0), 0.6),
            ([-10.0, -6.0], turned(-12.0), 1.0),
            ([84.0, 56.0], Vec::new(), 0.8),
            ([300.0, 8.0], Vec::new(), 1.0),
            (
                [40.0, 20.0],
                vec![Transform::Perspective(20.0), Transform::RotateY(80.0), Transform::Scale(3.0)],
                1.0,
            ),
        ];
        for (at, transform, opacity) in cases {
            let style = Style {
                transform,
                opacity: Some(opacity),
                ..Default::default()
            };
            let place = Placement {
                size: [20.0, 12.0],
                inset: [2.0, 2.0],
                at,
            };
            let back = gpu.cleared(w, h, [40, 90, 130, 255])?;
            let drawn = gpu.place_image(&source, &style, 1.0, place, (w, h))?;
            let mixed = gpu.blend_images("normal", &back, &drawn, 0)?;
            let expected = gpu.download(&gpu.run(include_str!("unpremultiply.wgsl"), w, h, &[&mixed], &[&[1.0]])?)?;
            let canvas = gpu.cleared(w, h, [40, 90, 130, 255])?;
            gpu.place_over(&source, &style, 1.0, place, &canvas)?;
            let got = gpu.download(&canvas)?;
            let worst = got.rgba.iter().zip(&expected.rgba).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(worst <= Some(2), "at {at:?}: off by {worst:?}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod filter_tests {
    use super::*;
    use crate::buffer::Buffer;

    #[test]
    fn filters_with_a_blur_match_the_cpu() -> Result<(), String> {
        let gpu = Gpu::new()?;
        let (width, height) = (40, 24);
        let rgba = (0..width * height)
            .flat_map(|i| [(i % 40 * 6) as u8, (i / 40 * 10) as u8, 90, if i % 40 < 30 { 255 } else { 80 }])
            .collect();
        let frame = Frame { width, height, rgba };
        let filters = [Filter::Brightness(1.2), Filter::Blur(1.5), Filter::Grayscale(0.5)];
        let got = gpu.download(&gpu.filters_within(&gpu.upload(&frame)?, &filters, 2.0)?)?;
        let mut cpu = Buffer::from_frame(&frame);
        filters.iter().for_each(|f| cpu.filter(*f, 2.0));
        // Compared premultiplied: the colour of a nearly clear pixel does not matter.
        let seen = |p: &[u8], c: usize| i32::from(p[c]) * if c == 3 { 255 } else { i32::from(p[3]) } / 255;
        for (a, b) in got.rgba.chunks(4).zip(cpu.to_frame().rgba.chunks(4)) {
            for c in 0..4 {
                assert!((seen(a, c) - seen(b, c)).abs() <= 2, "{a:?} != {b:?}");
            }
        }
        Ok(())
    }
}
