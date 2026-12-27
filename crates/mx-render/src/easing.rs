//! The editor's keyframe easings, ported from its keyframe engine.

/// Eased progress for a named easing at `u` in 0..=1. `step` holds the first value.
pub fn ease(name: &str, u: f64) -> Option<f64> {
    Some(match name {
        "step" => 0.0,
        "linear" => u,
        "bounce" => bounce(u),
        "bounce-in" => 1.0 - bounce(1.0 - u),
        "elastic" => elastic(u),
        "elastic-in" => 1.0 - elastic(1.0 - u),
        _ => bezier(curve(name)?, u),
    })
}

fn curve(name: &str) -> Option<[f64; 4]> {
    Some(match name {
        "ease" | "quad-inout" => [0.45, 0.0, 0.55, 1.0],
        "ease-in" | "cubic-in" => [0.32, 0.0, 0.67, 0.0],
        "ease-out" | "cubic-out" => [0.33, 1.0, 0.68, 1.0],
        "cubic-inout" => [0.65, 0.0, 0.35, 1.0],
        "sine-in" => [0.12, 0.0, 0.39, 0.0],
        "sine-out" => [0.61, 1.0, 0.88, 1.0],
        "sine-inout" => [0.37, 0.0, 0.63, 1.0],
        "quad-in" => [0.11, 0.0, 0.5, 0.0],
        "quad-out" => [0.5, 1.0, 0.89, 1.0],
        "quart-in" => [0.5, 0.0, 0.75, 0.0],
        "quart-out" => [0.25, 1.0, 0.5, 1.0],
        "quart-inout" => [0.76, 0.0, 0.24, 1.0],
        "quint-in" => [0.64, 0.0, 0.78, 0.0],
        "quint-out" => [0.22, 1.0, 0.36, 1.0],
        "quint-inout" => [0.83, 0.0, 0.17, 1.0],
        "expo-in" => [0.7, 0.0, 0.84, 0.0],
        "expo-out" => [0.16, 1.0, 0.3, 1.0],
        "expo-inout" => [0.87, 0.0, 0.13, 1.0],
        "circ-in" => [0.55, 0.0, 1.0, 0.45],
        "circ-out" => [0.0, 0.55, 0.45, 1.0],
        "circ-inout" => [0.85, 0.0, 0.15, 1.0],
        "back-in" => [0.36, 0.0, 0.66, -0.56],
        "back-out" => [0.34, 1.56, 0.64, 1.0],
        "back-inout" => [0.68, -0.6, 0.32, 1.6],
        _ => return None,
    })
}

/// CSS-style cubic bezier through (0,0), (x1,y1), (x2,y2), (1,1). Same iteration as the editor.
pub fn bezier([x1, y1, x2, y2]: [f64; 4], u: f64) -> f64 {
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let x_at = |t: f64| ((ax * t + bx) * t + cx) * t;
    let mut t = u;
    let mut ok = false;
    for _ in 0..8 {
        let x = x_at(t) - u;
        if x.abs() < 1e-7 {
            ok = true;
            break;
        }
        let d = (3.0 * ax * t + 2.0 * bx) * t + cx;
        if d.abs() < 1e-6 {
            break;
        }
        t -= x / d;
    }
    if !ok && (0.0..=1.0).contains(&t) && (x_at(t) - u).abs() < 1e-6 {
        ok = true;
    }
    if !ok || !(0.0..=1.0).contains(&t) {
        let (mut low, mut high) = (0.0, 1.0);
        t = u;
        for _ in 0..32 {
            if x_at(t) < u {
                low = t;
            } else {
                high = t;
            }
            t = (low + high) / 2.0;
        }
    }
    ((ay * t + by) * t + cy) * t
}

fn bounce(mut u: f64) -> f64 {
    let (n, d) = (7.5625, 2.75);
    let base = if u < 1.0 / d {
        0.0
    } else if u < 2.0 / d {
        u -= 1.5 / d;
        0.75
    } else if u < 2.5 / d {
        u -= 2.25 / d;
        0.9375
    } else {
        u -= 2.625 / d;
        0.984375
    };
    n * u * u + base
}

// The editor uses 2.0944, not 2π/3. Keep it, so that frames match.
#[allow(clippy::approx_constant)]
fn elastic(u: f64) -> f64 {
    if u <= 0.0 || u >= 1.0 {
        return u;
    }
    (-10.0 * u).exp2() * ((u * 10.0 - 0.75) * 2.0944).sin() + 1.0
}

/// What the editor does after a track's last key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    Clamp,
    Loop,
    PingPong,
}

/// Folds `t` back into a track whose first and last keys are at `first` and `last`.
pub fn wrap_time(t: f64, first: f64, last: f64, wrap: Wrap) -> f64 {
    let length = last - first;
    if wrap == Wrap::Clamp || t <= last || length <= 0.0 {
        return t;
    }
    let turns = ((t - first) / length).floor();
    let into = (t - first) % length;
    if wrap == Wrap::PingPong && turns % 2.0 != 0.0 {
        last - into
    } else {
        first + into
    }
}
