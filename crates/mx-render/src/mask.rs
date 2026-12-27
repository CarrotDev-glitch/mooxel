//! Pen, rectangle and ellipse masks, with the editor's data and combining rules.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Add,
    Subtract,
    Intersect,
    None,
}

#[derive(Debug, Clone)]
pub struct Mask {
    pub mode: Mode,
    pub invert: bool,
    pub closed: bool,
    /// 0 to 100.
    pub opacity: f64,
    /// Pixels.
    pub feather: f64,
    pub expansion: f64,
    /// Anchor, incoming and outgoing handle: x, y, ix, iy, ox, oy, as fractions of the layer.
    pub points: Vec<[f64; 6]>,
}

/// Reads the editor's `mfMasks` list. Entries without usable points are skipped, as the editor does.
pub fn parse(list: &Value) -> Vec<Mask> {
    let number = |v: &Value, d: f64, lo: f64, hi: f64| v.as_f64().unwrap_or(d).clamp(lo, hi);
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let raw = m["pts"].as_array()?;
            if !(2..=300).contains(&raw.len()) {
                return None;
            }
            let points = raw
                .iter()
                .map(|p| {
                    let p = p.as_array().filter(|p| p.len() >= 2)?;
                    Some(std::array::from_fn(|i| p.get(i).map_or(0.0, |v| number(v, 0.0, -20.0, 21.0))))
                })
                .collect::<Option<Vec<[f64; 6]>>>()?;
            let off = |v: &Value| v.as_f64() == Some(0.0) || v.as_bool() == Some(false);
            Some(Mask {
                mode: match m["mode"].as_str() {
                    Some("sub") => Mode::Subtract,
                    Some("int") => Mode::Intersect,
                    Some("none") => Mode::None,
                    _ => Mode::Add,
                },
                invert: m["inv"].as_f64().is_some_and(|v| v != 0.0) || m["inv"].as_bool() == Some(true),
                closed: !off(&m["closed"]),
                opacity: number(&m["o"], 100.0, 0.0, 100.0),
                feather: number(&m["f"], 0.0, 0.0, 500.0),
                expansion: number(&m["e"], 0.0, -300.0, 300.0),
                points,
            })
        })
        .collect()
}

/// The closed bezier outline as a polyline in pixels.
fn outline(points: &[[f64; 6]], w: f64, h: f64) -> Vec<[f64; 2]> {
    const STEPS: usize = 32;
    let mut out = Vec::with_capacity(points.len() * STEPS);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let c = [[a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]];
        for step in 0..STEPS {
            let t = step as f64 / STEPS as f64;
            let u = 1.0 - t;
            let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            out.push([
                (0..4).map(|j| k[j] * c[j][0]).sum::<f64>() * w,
                (0..4).map(|j| k[j] * c[j][1]).sum::<f64>() * h,
            ]);
        }
    }
    out
}

/// Nonzero winding with four samples per pixel row and exact horizontal coverage.
fn fill(poly: &[[f64; 2]], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    for (y, row) in out.chunks_mut(w).enumerate() {
        for sub in 0..4 {
            let at = y as f64 + (f64::from(sub) + 0.5) / 4.0;
            let mut hits: Vec<(f64, i32)> = Vec::new();
            for (i, a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                if (a[1] <= at) != (b[1] <= at) {
                    let x = a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                    hits.push((x, if b[1] > a[1] { 1 } else { -1 }));
                }
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in hits.windows(2) {
                winding += pair[0].1;
                if winding == 0 {
                    continue;
                }
                let (from, to) = (pair[0].0.clamp(0.0, w as f64), pair[1].0.clamp(0.0, w as f64));
                for (x, v) in row.iter_mut().enumerate().take(to.ceil() as usize).skip(from as usize) {
                    *v += (to.min(x as f64 + 1.0) - from.max(x as f64)).max(0.0) as f32 / 4.0;
                }
            }
        }
    }
    out
}

/// Grows (positive) or shrinks a filled shape by `by` pixels, with round joins.
fn expand(cover: &mut [f32], poly: &[[f64; 2]], w: usize, by: f64) {
    let h = cover.len() / w;
    let reach = by.abs();
    let mut near = vec![f64::INFINITY; cover.len()];
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let lo = |u: f64, v: f64| (u.min(v) - reach - 1.0).max(0.0) as usize;
        let hi = |u: f64, v: f64, n: usize| ((u.max(v) + reach + 2.0).max(0.0) as usize).min(n);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        for y in lo(a[1], b[1])..hi(a[1], b[1], h) {
            for x in lo(a[0], b[0])..hi(a[0], b[0], w) {
                let (px, py) = (x as f64 + 0.5 - a[0], y as f64 + 0.5 - a[1]);
                let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
                let d = (px - t * dx).hypot(py - t * dy);
                let slot = &mut near[y * w + x];
                *slot = slot.min(d);
            }
        }
    }
    for (c, d) in cover.iter_mut().zip(near) {
        let band = (reach + 0.5 - d).clamp(0.0, 1.0) as f32;
        *c = if by > 0.0 { c.max(band) } else { c.min(1.0 - band) };
    }
}

fn gaussian(cover: &mut [f32], w: usize, sigma: f64) {
    let h = cover.len() / w;
    let radius = (3.0 * sigma).ceil() as isize;
    let weights: Vec<f64> = (-radius..=radius)
        .map(|i| (-0.5 * (i * i) as f64 / (sigma * sigma)).exp())
        .collect();
    let total: f64 = weights.iter().sum();
    for (step, len, lines, stride) in [(1, w, h, w), (w, h, w, 1)] {
        let source = cover.to_vec();
        for line in 0..lines {
            for i in 0..len {
                let mut sum = 0.0;
                for (weight, k) in weights.iter().zip(-radius..=radius) {
                    // Outside the layer the edge value carries on.
                    let j = (i as isize + k).clamp(0, len as isize - 1) as usize;
                    sum += weight * f64::from(source[line * stride + j * step]);
                }
                cover[line * stride + i * step] = (sum / total) as f32;
            }
        }
    }
}

/// Coverage of a layer of `width` x `height` pixels, or `None` if no mask is active.
pub fn coverage(masks: &[Mask], width: u32, height: u32) -> Option<Vec<f32>> {
    coverage_in(masks, [f64::from(width), f64::from(height)], [0.0; 2], width, height)
}

/// As [`coverage`], over a `width` x `height` frame that holds a `layer`-sized box at `offset`.
pub fn coverage_in(masks: &[Mask], layer: [f64; 2], offset: [f64; 2], width: u32, height: u32) -> Option<Vec<f32>> {
    let (w, h) = (width as usize, height as usize);
    let mut current: Option<Vec<f32>> = None;
    for m in masks.iter().filter(|m| m.closed && m.mode != Mode::None) {
        let mut poly = outline(&m.points, layer[0], layer[1]);
        for q in &mut poly {
            *q = [q[0] + offset[0], q[1] + offset[1]];
        }
        let mut cover = fill(&poly, w, h);
        if m.expansion.abs() > 0.01 {
            expand(&mut cover, &poly, w, m.expansion);
        }
        if m.feather > 0.05 {
            gaussian(&mut cover, w, m.feather / 2.0);
        }
        if m.invert {
            cover.iter_mut().for_each(|v| *v = 1.0 - *v);
        }
        let opacity = (m.opacity / 100.0) as f32;
        let first = current.is_none();
        let base = if m.mode == Mode::Subtract { 1.0 } else { 0.0 };
        let total = current.get_or_insert_with(|| vec![base; w * h]);
        for (t, c) in total.iter_mut().zip(cover) {
            let a = c.min(1.0) * opacity;
            *t = match m.mode {
                Mode::Subtract => *t * (1.0 - a),
                Mode::Intersect if !first => *t * a,
                _ => *t + a * (1.0 - *t),
            };
        }
    }
    current
}
