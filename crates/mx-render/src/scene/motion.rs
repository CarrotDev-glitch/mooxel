//! Motion paths (`data-mfMpath`, or `mpath` in templates), as the editor's `mfMotionPath` script runs them.
//! The path moves the layer's centre; with `orient` it also sets the layer's rotation.

use serde_json::Value;

/// Where the layer's centre is, in CSS pixels, and the rotation in degrees if the path sets it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub centre: [f64; 2],
    pub rotation: Option<f64>,
}

fn ease(name: &str, u: f64) -> f64 {
    match name {
        "linear" => u,
        "in" => u * u * u,
        "out" => 1.0 - (1.0 - u).powi(3),
        "sine" => -((std::f64::consts::PI * u).cos() - 1.0) / 2.0,
        "expo" if u >= 1.0 => 1.0,
        "expo" => 1.0 - 2f64.powf(-10.0 * u),
        "bounce" => crate::easing::ease("bounce", u).unwrap_or(u),
        _ if u < 0.5 => 4.0 * u * u * u,
        _ => 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0,
    }
}

/// The path as a polyline with the length travelled at each point. Smooth paths are Catmull-Rom curves.
fn polyline(p: &[[f64; 2]], closed: bool, smooth: bool) -> Vec<([f64; 2], f64)> {
    let n = p.len();
    let mut out: Vec<([f64; 2], f64)> = vec![(p[0], 0.0)];
    for i in 0..if closed { n } else { n - 1 } {
        let at = |back: usize, ahead: usize| {
            if closed {
                p[(i + n + ahead - back) % n]
            } else {
                p[(i + ahead).saturating_sub(back).min(n - 1)]
            }
        };
        let (p0, p1, p2, p3) = (at(1, 0), at(0, 0), at(0, 1), at(0, 2));
        let curve = smooth && n > 2;
        let steps = if curve {
            (((p2[0] - p1[0]).hypot(p2[1] - p1[1]) / 3.0).ceil()).clamp(8.0, 80.0) as usize
        } else {
            1
        };
        for k in 1..=steps {
            let t = k as f64 / steps as f64;
            let u = 1.0 - t;
            let q = std::array::from_fn(|j| {
                if curve {
                    let c1 = p1[j] + (p2[j] - p0[j]) / 6.0;
                    let c2 = p2[j] - (p3[j] - p1[j]) / 6.0;
                    u * u * u * p1[j] + 3.0 * u * u * t * c1 + 3.0 * u * t * t * c2 + t * t * t * p2[j]
                } else {
                    p1[j] + (p2[j] - p1[j]) * t
                }
            });
            let q: [f64; 2] = q;
            let (last, travelled) = out[out.len() - 1];
            out.push((q, travelled + (q[0] - last[0]).hypot(q[1] - last[1])));
        }
    }
    out
}

fn at_length(line: &[([f64; 2], f64)], s: f64) -> [f64; 2] {
    let total = line[line.len() - 1].1;
    let s = s.clamp(0.0, total);
    let hi = line.partition_point(|p| p.1 <= s).clamp(1, line.len() - 1);
    let (a, b) = (line[hi - 1], line[hi]);
    let t = if b.1 - a.1 > 1e-9 { (s - a.1) / (b.1 - a.1) } else { 0.0 };
    std::array::from_fn(|i| a.0[i] + (b.0[i] - a.0[i]) * t)
}

/// `None` if the text is not a usable path or the path is switched off.
pub fn place(raw: &str, board: [f64; 2], t: f64) -> Option<Place> {
    let m: Value = serde_json::from_str(raw).ok()?;
    let number = |k: &str, d: f64, lo: f64, hi: f64| m[k].as_f64().unwrap_or(d).clamp(lo, hi);
    let flag = |k: &str, d: bool| match &m[k] {
        Value::Null => d,
        v => v.as_bool().unwrap_or_else(|| v.as_f64().is_some_and(|v| v != 0.0)),
    };
    let raw_points = m["pts"].as_array().filter(|p| (2..=400).contains(&p.len()))?;
    let points = raw_points
        .iter()
        .map(|p| Some([0, 1].map(|i| p[i].as_f64().map(|v| v.clamp(-5.0, 6.0) * board[i]))))
        .map(|p| match p? {
            [Some(x), Some(y)] => Some([x, y]),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    if !flag("on", true) {
        return None;
    }
    let closed = flag("closed", false) && points.len() >= 3;
    let line = polyline(&points, closed, flag("smooth", true));
    let total = line[line.len() - 1].1;
    if total <= 0.0 {
        return None;
    }

    let cycles = (t - number("t0", 0.0, 0.0, 3600.0)) / number("dur", 3.0, 0.05, 3600.0);
    let g = match m["loop"].as_str() {
        _ if cycles <= 0.0 => 0.0,
        Some("loop") => cycles.fract(),
        Some("pingpong") if cycles.floor() % 2.0 != 0.0 => 1.0 - cycles.fract(),
        Some("pingpong") => cycles.fract(),
        _ => cycles.min(1.0),
    };
    let mut u = ease(m["ease"].as_str().unwrap_or("inout"), g.clamp(0.0, 1.0));
    if flag("rev", false) {
        u = 1.0 - u;
    }
    let (from, to) = (number("from", 0.0, 0.0, 100.0), number("to", 100.0, 0.0, 100.0));
    let s = ((from + (to - from) * u) / 100.0).clamp(0.0, 1.0) * total;

    let point = at_length(&line, s);
    let rotation = flag("orient", false).then(|| {
        let d = (total * 0.008).max(3.0);
        let wrap = |v: f64| if closed { v.rem_euclid(total) } else { v.clamp(0.0, total) };
        let (a, b) = (at_length(&line, wrap(s - d)), at_length(&line, wrap(s + d)));
        (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees() + number("rot", 0.0, -360.0, 360.0)
    });
    let offset = [number("ox", 0.0, -5000.0, 5000.0), number("oy", 0.0, -5000.0, 5000.0)];
    Some(Place {
        centre: [point[0] + offset[0], point[1] + offset[1]],
        rotation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travels_by_length_with_the_editors_loops() {
        let at = |extra: &str, t: f64| {
            let raw = format!(r#"{{"pts":[[0,0],[1,0],[1,1]],"smooth":0,"ease":"linear","dur":2{extra}}}"#);
            place(&raw, [100.0, 300.0], t).unwrap()
        };
        // 100 px across, then 300 px down: half the length is 100 px into the second leg.
        assert_eq!(at("", 1.0).centre, [100.0, 100.0]);
        assert_eq!(at("", 9.0).centre, [100.0, 300.0]);
        assert_eq!(at(r#","loop":"loop""#, 3.0).centre, [100.0, 100.0]);
        assert_eq!(at(r#","loop":"pingpong""#, 3.5).centre, [100.0, 0.0]);
        assert_eq!(at(r#","rev":1,"ox":5"#, 0.0).centre, [105.0, 300.0]);
        assert_eq!(at(r#","orient":1,"rot":10"#, 1.5).rotation, Some(100.0));
        assert!(place(r#"{"pts":[[0,0],[1,1]],"on":0}"#, [1.0, 1.0], 0.0).is_none());
    }
}
