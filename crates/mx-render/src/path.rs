//! SVG path data drawn as the editor draws shape paths: a `0 0 100 100` view box stretched over the layer,
//! with a stroke whose width does not stretch.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subpath {
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
}

const CURVE_STEPS: usize = 32;
const MAX_POINTS: usize = 20_000;

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.at += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }

    fn number(&mut self) -> Option<f64> {
        self.skip();
        let start = self.at;
        let (mut dot, mut exp) = (false, false);
        while let Some(&c) = self.s.get(self.at) {
            let sign = (c == b'-' || c == b'+') && (self.at == start || matches!(self.s[self.at - 1], b'e' | b'E'));
            if c.is_ascii_digit() || sign {
            } else if c == b'.' && !dot && !exp {
                dot = true;
            } else if matches!(c, b'e' | b'E') && !exp && self.at > start {
                exp = true;
            } else {
                break;
            }
            self.at += 1;
        }
        std::str::from_utf8(&self.s[start..self.at])
            .ok()?
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
    }

    fn numbers<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.number()?;
        }
        Some(out)
    }
}

/// Reads `M L H V C S Q T Z`, absolute and relative. Arcs are not written by the editor and are an error.
pub fn parse(d: &str) -> Result<Vec<Subpath>, String> {
    let bad = || format!("unsupported path: {}", d.chars().take(60).collect::<String>());
    let mut r = Reader { s: d.as_bytes(), at: 0 };
    let mut out: Vec<Subpath> = Vec::new();
    let mut current = Subpath::default();
    let (mut at, mut start) = ([0.0; 2], [0.0; 2]);
    // Last control point, for the smooth commands.
    let (mut cubic, mut quad) = (None::<[f64; 2]>, None::<[f64; 2]>);
    let mut command = 0u8;
    let mut total = 0;
    loop {
        if let Some(c) = r.command() {
            command = c;
        } else {
            r.skip();
            if r.at >= r.s.len() {
                break;
            }
            if command == 0 || command.eq_ignore_ascii_case(&b'Z') {
                return Err(bad());
            }
        }
        let base = if command.is_ascii_lowercase() { at } else { [0.0; 2] };
        let point = |x: f64, y: f64| [x + base[0], y + base[1]];
        let (mut new_cubic, mut new_quad) = (None, None);
        let before = current.points.len();
        let mirror = |c: Option<[f64; 2]>| c.map_or(at, |c| [2.0 * at[0] - c[0], 2.0 * at[1] - c[1]]);
        let upper = command.to_ascii_uppercase();
        if upper != b'M' && upper != b'Z' && current.points.is_empty() {
            current.points.push(at);
        }
        match upper {
            b'M' => {
                let [x, y] = r.numbers().ok_or_else(bad)?;
                if current.points.len() > 1 {
                    out.push(std::mem::take(&mut current));
                }
                at = point(x, y);
                start = at;
                current = Subpath {
                    points: vec![at],
                    closed: false,
                };
                // Further pairs are line commands.
                command = if command == b'm' { b'l' } else { b'L' };
            }
            b'L' => {
                let [x, y] = r.numbers().ok_or_else(bad)?;
                at = point(x, y);
                current.points.push(at);
            }
            b'H' => {
                let x = r.number().ok_or_else(bad)?;
                at = [x + base[0], at[1]];
                current.points.push(at);
            }
            b'V' => {
                let y = r.number().ok_or_else(bad)?;
                at = [at[0], y + base[1]];
                current.points.push(at);
            }
            b'C' | b'S' => {
                let c1 = if upper == b'C' {
                    let [x, y] = r.numbers().ok_or_else(bad)?;
                    point(x, y)
                } else {
                    mirror(cubic)
                };
                let [a, b, x, y] = r.numbers().ok_or_else(bad)?;
                let (c2, end) = (point(a, b), point(x, y));
                for i in 1..=CURVE_STEPS {
                    let t = i as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    current
                        .points
                        .push(std::array::from_fn(|j| k[0] * at[j] + k[1] * c1[j] + k[2] * c2[j] + k[3] * end[j]));
                }
                new_cubic = Some(c2);
                at = end;
            }
            b'Q' | b'T' => {
                let c = if upper == b'Q' {
                    let [x, y] = r.numbers().ok_or_else(bad)?;
                    point(x, y)
                } else {
                    mirror(quad)
                };
                let [x, y] = r.numbers().ok_or_else(bad)?;
                let end = point(x, y);
                for i in 1..=CURVE_STEPS {
                    let t = i as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    current
                        .points
                        .push(std::array::from_fn(|j| u * u * at[j] + 2.0 * u * t * c[j] + t * t * end[j]));
                }
                new_quad = Some(c);
                at = end;
            }
            b'Z' => {
                if current.points.len() > 1 {
                    current.closed = true;
                    out.push(std::mem::take(&mut current));
                }
                current = Subpath::default();
                at = start;
            }
            _ => return Err(bad()),
        }
        (cubic, quad) = (new_cubic, new_quad);
        total += current.points.len().saturating_sub(before);
        if total > MAX_POINTS {
            return Err("path is too long".into());
        }
    }
    if current.points.len() > 1 {
        out.push(current);
    }
    Ok(out)
}

/// Coverage of the filled shape on a `w` x `h` grid. Open subpaths are closed, as SVG does.
pub fn fill(shapes: &[Subpath], w: usize, h: usize, even_odd: bool) -> Vec<f32> {
    let edges: Vec<([f64; 2], [f64; 2])> = shapes
        .iter()
        .flat_map(|s| (0..s.points.len()).map(|i| (s.points[i], s.points[(i + 1) % s.points.len()])))
        .collect();
    let mut out = vec![0.0f32; w * h];
    for (y, row) in out.chunks_mut(w.max(1)).enumerate() {
        for sub in 0..4 {
            let at = y as f64 + (f64::from(sub) + 0.5) / 4.0;
            let mut hits: Vec<(f64, i32)> = edges
                .iter()
                .filter(|(a, b)| (a[1] <= at) != (b[1] <= at))
                .map(|(a, b)| {
                    let x = a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                    (x, if b[1] > a[1] { 1 } else { -1 })
                })
                .collect();
            hits.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0i32;
            for pair in hits.windows(2) {
                winding += pair[0].1;
                let inside = if even_odd { winding.rem_euclid(2) != 0 } else { winding != 0 };
                if !inside {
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

/// Line style in pixels.
#[derive(Debug, Clone, Copy)]
pub struct Stroke {
    pub width: f64,
    /// Lengths of the painted and empty parts. `None` is a solid line.
    pub dash: Option<[f64; 2]>,
    pub round_caps: bool,
}

struct Segment {
    a: [f64; 2],
    b: [f64; 2],
    /// Whether the end is cut flat rather than rounded.
    flat: [bool; 2],
}

fn segments(shape: &Subpath, stroke: &Stroke, out: &mut Vec<Segment>) {
    let mut points = shape.points.clone();
    if shape.closed {
        points.extend(shape.points.first().copied());
    }
    let flat_caps = !stroke.round_caps;
    let Some([on, off]) = stroke.dash.filter(|d| d[0] >= 0.0 && d[0] + d[1] > 0.5) else {
        let last = points.len().saturating_sub(2);
        for (i, pair) in points.windows(2).enumerate() {
            let flat = [!shape.closed && flat_caps && i == 0, !shape.closed && flat_caps && i == last];
            out.push(Segment {
                a: pair[0],
                b: pair[1],
                flat,
            });
        }
        return;
    };
    // `left` is what remains of the current dash or gap.
    let (mut painting, mut left, mut starts) = (true, on, true);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= 0.0 {
            continue;
        }
        let along = |d: f64| [a[0] + (b[0] - a[0]) * d / length, a[1] + (b[1] - a[1]) * d / length];
        let mut done = 0.0;
        while done < length {
            let step = left.min(length - done);
            left -= step;
            let ends = left <= 1e-9;
            if painting {
                if out.len() >= MAX_POINTS {
                    return;
                }
                out.push(Segment {
                    a: along(done),
                    b: along(done + step),
                    flat: [flat_caps && starts, flat_caps && ends],
                });
                starts = false;
            }
            done += step;
            if ends {
                painting = !painting;
                left = if painting { on } else { off };
                starts = true;
            }
        }
    }
}

/// Coverage of the stroked outline on a `w` x `h` grid, with round joins.
pub fn stroke(shapes: &[Subpath], stroke: &Stroke, w: usize, h: usize) -> Vec<f32> {
    let mut list = Vec::new();
    for shape in shapes {
        segments(shape, stroke, &mut list);
    }
    let half = stroke.width / 2.0;
    let mut out = vec![0.0f32; w * h];
    for s in list {
        let reach = half + 1.0;
        let range = |u: f64, v: f64, n: usize| {
            let lo = (u.min(v) - reach).max(0.0) as usize;
            let hi = ((u.max(v) + reach + 1.0).max(0.0) as usize).min(n);
            lo..hi
        };
        let (dx, dy) = (s.b[0] - s.a[0], s.b[1] - s.a[1]);
        let length = dx.hypot(dy);
        let dir = if length > 1e-9 { [dx / length, dy / length] } else { [1.0, 0.0] };
        for y in range(s.a[1], s.b[1], h) {
            for x in range(s.a[0], s.b[0], w) {
                let (px, py) = (x as f64 + 0.5 - s.a[0], y as f64 + 0.5 - s.a[1]);
                let t = px * dir[0] + py * dir[1];
                let across = (py * dir[0] - px * dir[1]).abs();
                let mut cover = if (t < 0.0 && !s.flat[0]) || (t > length && !s.flat[1]) {
                    let end = if t < 0.0 { 0.0 } else { length };
                    half + 0.5 - (t - end).hypot(across)
                } else {
                    half + 0.5 - across
                };
                if s.flat[0] {
                    cover = cover.min(t + 0.5);
                }
                if s.flat[1] {
                    cover = cover.min(length - t + 0.5);
                }
                let slot = &mut out[y * w + x];
                *slot = slot.max(cover.clamp(0.0, 1.0) as f32);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_fills_and_strokes() {
        let shapes = parse("M2 2 H8 V8 H2 Z").unwrap();
        assert!(shapes[0].closed);
        let cover = fill(&shapes, 10, 10, true);
        assert_eq!((cover[55], cover[0]), (1.0, 0.0));
        let line = stroke(
            &shapes,
            &Stroke {
                width: 2.0,
                dash: None,
                round_caps: false,
            },
            10,
            10,
        );
        assert_eq!((line[25], line[55]), (1.0, 0.0));
        assert!(parse("M0 0 A 1 1 0 0 0 1 1").is_err());
        assert!(parse("junk").is_err());
    }
}
