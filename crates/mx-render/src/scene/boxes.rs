//! Box decorations the box shader does not paint: further and inset shadows, and dashed, dotted and double borders.

use crate::buffer::{over, premultiply, rounded_coverage, Buffer};
use crate::{css, path};

/// A rounded box or ellipse, in buffer pixels.
#[derive(Debug, Clone, Copy)]
pub struct Shape {
    pub centre: [f64; 2],
    pub half: [f64; 2],
    /// Top left, top right, bottom right, bottom left.
    pub radii: [f64; 4],
    pub ellipse: bool,
}

impl Shape {
    /// The shape `by` pixels inside this one; negative grows it. Square corners stay square.
    pub fn shrink(&self, by: f64) -> Self {
        Self {
            half: self.half.map(|v| (v - by).max(0.0)),
            radii: self.radii.map(|r| if r > 0.0 { (r - by).max(0.0) } else { 0.0 }),
            ..*self
        }
    }

    fn cover(&self, width: usize, height: usize, offset: [f64; 2]) -> Vec<f32> {
        (0..width * height)
            .map(|i| {
                if self.half[0] <= 0.0 || self.half[1] <= 0.0 {
                    return 0.0;
                }
                let p = [
                    (i % width) as f64 + 0.5 - self.centre[0] - offset[0],
                    (i / width) as f64 + 0.5 - self.centre[1] - offset[1],
                ];
                rounded_coverage(p, self.half, self.radii, self.ellipse) as f32
            })
            .collect()
    }
}

fn blurred(cover: Vec<f32>, width: usize, height: usize, sigma: f64) -> Vec<f32> {
    let mut soft = Buffer {
        width,
        height,
        data: cover.iter().map(|v| [*v; 4]).collect(),
    };
    soft.blur(sigma, sigma);
    soft.data.iter().map(|v| v[3]).collect()
}

fn paint(out: &mut Buffer, colour: css::Rgba, cover: impl IntoIterator<Item = f32>) {
    for (c, k) in out.data.iter_mut().zip(cover) {
        let mut top = colour;
        top[3] *= k.clamp(0.0, 1.0);
        *c = over(premultiply(top), *c);
    }
}

/// Outer shadows onto `out`, the first of the list on top. They never show inside the border box.
pub fn outer_shadows(out: &mut Buffer, border_box: Shape, shadows: &[css::BoxShadow], px: f64) {
    let (w, h) = (out.width, out.height);
    let outside = border_box.cover(w, h, [0.0; 2]);
    for s in shadows.iter().rev().filter(|s| !s.inset) {
        let cast = border_box.shrink(-s.spread * px).cover(w, h, s.shadow.offset.map(|v| v * px));
        let soft = blurred(cast, w, h, s.shadow.blur * px / 2.0);
        paint(
            out,
            s.shadow.colour,
            soft.iter().zip(&outside).map(|(a, inside)| a * (1.0 - inside)),
        );
    }
}

/// Inset shadows onto `out`, inside the padding box.
pub fn inset_shadows(out: &mut Buffer, padding_box: Shape, shadows: &[css::BoxShadow], px: f64) {
    let (w, h) = (out.width, out.height);
    let clip = padding_box.cover(w, h, [0.0; 2]);
    for s in shadows.iter().rev().filter(|s| s.inset) {
        let hole = padding_box.shrink(s.spread * px).cover(w, h, s.shadow.offset.map(|v| v * px));
        let soft = blurred(hole, w, h, s.shadow.blur * px / 2.0);
        paint(out, s.shadow.colour, soft.iter().zip(&clip).map(|(a, inside)| (1.0 - a) * inside));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dashed,
    Dotted,
    Double,
}

/// The number of dashes of length `dash`, and the gap, that start and end a line of `length` with a dash.
fn fitted(length: f64, dash: f64, gap: f64) -> Option<f64> {
    let n = ((length + gap) / (dash + gap)).floor();
    [n, n + 1.0]
        .into_iter()
        .filter(|n| *n >= 2.0)
        .map(|n| (length - n * dash) / (n - 1.0))
        .filter(|g| *g > 0.0)
        .min_by(|a, b| (a - gap).abs().total_cmp(&(b - gap).abs()))
}

/// Coverage of a border of `width` pixels. Dash placement follows Chromium's rules from memory and has not been
/// compared with a frame.
pub fn border(shape: Shape, width: f64, kind: Kind, px: f64, size: (usize, usize)) -> Vec<f32> {
    let (w, h) = size;
    let band = |from: f64, to: f64| -> Vec<f32> {
        let outer = shape.shrink(from).cover(w, h, [0.0; 2]);
        let inner = shape.shrink(to).cover(w, h, [0.0; 2]);
        outer.iter().zip(inner).map(|(a, b)| (a - b).max(0.0)).collect()
    };
    let css_width = width / px;
    if kind == Kind::Double {
        if css_width < 3.0 {
            return band(0.0, width);
        }
        let stripe = ((css_width + 1.0) / 3.0).floor() * px;
        return band(0.0, stripe)
            .iter()
            .zip(band(width - stripe, width))
            .map(|(a, b)| a + b)
            .collect();
    }
    let round = kind == Kind::Dotted;
    let (dash, gap) = match kind {
        Kind::Dotted => (0.01, 2.0 * width),
        _ if css_width >= 3.0 => (2.0 * width, width),
        _ => (3.0 * width, 2.0 * width),
    };
    let mid = shape.shrink(width / 2.0);
    let [cx, cy] = mid.centre;
    let [hw, hh] = mid.half;
    let (left, top, right, bottom) = (cx - hw, cy - hh, cx + hw, cy + hh);
    let line = |shapes: &[path::Subpath], dash: f64, gap: f64| {
        let stroke = path::Stroke {
            width,
            dash: Some([dash, gap]),
            round_caps: round,
        };
        path::stroke(shapes, &stroke, w, h)
    };
    let mut cover = vec![0.0f32; w * h];
    let mut add = |d: String, dash: f64, gap: f64| {
        if let Ok(shapes) = path::parse(&d) {
            for (c, k) in cover.iter_mut().zip(line(&shapes, dash, gap)) {
                *c = c.max(k);
            }
        }
    };
    if !shape.ellipse && shape.radii == [0.0; 4] {
        // Each side on its own, so that the corners are filled. Dots sit half a width in from the ends.
        let end = if round { 0.0 } else { width / 2.0 };
        for (a, b) in [
            ([left - end, top], [right + end, top]),
            ([left - end, bottom], [right + end, bottom]),
            ([left, top - end], [left, bottom + end]),
            ([right, top - end], [right, bottom + end]),
        ] {
            let length = (b[0] - a[0]) + (b[1] - a[1]);
            let gap = fitted(length, dash, gap).unwrap_or(gap);
            add(format!("M {} {} L {} {}", a[0], a[1], b[0], b[1]), dash, gap);
        }
    } else {
        // One run round the whole outline, scaled to a whole number of periods.
        let (d, length) = if shape.ellipse {
            let k = 0.552_284_75;
            let d = format!(
                "M {right} {cy} C {right} {y1} {x1} {bottom} {cx} {bottom} C {x0} {bottom} {left} {y1} {left} {cy} \
                 C {left} {y0} {x0} {top} {cx} {top} C {x1} {top} {right} {y0} {right} {cy} Z",
                x0 = cx - hw * k,
                x1 = cx + hw * k,
                y0 = cy - hh * k,
                y1 = cy + hh * k,
            );
            let l = ((hw - hh) / (hw + hh).max(1e-9)).powi(2);
            (
                d,
                std::f64::consts::PI * (hw + hh) * (1.0 + 3.0 * l / (10.0 + (4.0 - 3.0 * l).sqrt())),
            )
        } else {
            let [a, b, c, e] = mid.radii;
            let d = format!(
                "M {} {top} L {} {top} Q {right} {top} {right} {} L {right} {} Q {right} {bottom} {} {bottom} \
                 L {} {bottom} Q {left} {bottom} {left} {} L {left} {} Q {left} {top} {} {top} Z",
                left + a,
                right - b,
                top + b,
                bottom - c,
                right - c,
                left + e,
                bottom - e,
                top + a,
                left + a,
            );
            let corners = a + b + c + e;
            (d, 4.0 * (hw + hh) - 2.0 * corners + std::f64::consts::FRAC_PI_2 * corners)
        };
        let scale = length / ((length / (dash + gap)).round().max(1.0) * (dash + gap));
        add(d, dash * scale, gap * scale);
    }
    // Nothing outside the border band.
    cover.iter().zip(band(0.0, width)).map(|(a, b)| a.min(b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_leave_gaps() {
        let shape = Shape {
            centre: [30.0, 30.0],
            half: [27.0, 27.0],
            radii: [0.0; 4],
            ellipse: false,
        };
        let at = |c: &[f32], x: usize, y: usize| c[y * 60 + x];
        let double = border(shape, 9.0, Kind::Double, 1.0, (60, 60));
        assert_eq!([4, 7, 10, 30].map(|y| at(&double, 30, y)), [1.0, 0.0, 1.0, 0.0]);
        for kind in [Kind::Dashed, Kind::Dotted] {
            let cover = border(shape, 6.0, kind, 1.0, (60, 60));
            let row: Vec<f32> = (3..57).map(|x| at(&cover, x, 6)).collect();
            assert!(row.iter().any(|v| *v > 0.9) && row.iter().any(|v| *v < 0.1), "{kind:?}: {row:?}");
            assert_eq!(at(&cover, 30, 30), 0.0);
        }
        assert_eq!(fitted(100.0, 10.0, 5.0), Some(5.0));
    }
}
