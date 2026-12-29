//! Keyframe values at a time, as the editor's keyframe engine reads them.

use crate::easing::{self, Wrap};
use crate::{Key, Layer};
use serde_json::Value;

pub fn number(n: &serde_json::Number) -> f64 {
    n.as_f64().unwrap_or(0.0)
}

pub fn track<'a>(layer: &'a Layer, name: &str) -> Option<&'a [Key]> {
    layer.keys.as_ref()?.get(name).map(Vec::as_slice).filter(|k| !k.is_empty())
}

/// The keys around `t` and the eased progress from the first to the second.
pub fn span(keys: &[Key], t: f64, wrap: Wrap) -> Option<(&Key, &Key, f64)> {
    let (first, last) = (keys.first()?, keys.last()?);
    let t = easing::wrap_time(t, number(&first.time), number(&last.time), wrap);
    if t <= number(&first.time) {
        return Some((first, first, 0.0));
    }
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (from, to) = (number(&a.time), number(&b.time));
        if t < to {
            let u = (t - from) / (to - from).max(1e-9);
            return Some((a, b, progress(a, u)));
        }
    }
    Some((last, last, 0.0))
}

fn progress(key: &Key, u: f64) -> f64 {
    if key.extra.get("interp").and_then(Value::as_str) == Some("step") {
        return 0.0;
    }
    let name = key.ease.as_deref().unwrap_or("ease");
    if name == "custom" {
        if let Some(b) = key.extra.get("bez").and_then(Value::as_array) {
            let v: Vec<f64> = b.iter().filter_map(Value::as_f64).collect();
            if let [a, b, c, d] = v[..] {
                return easing::bezier([a, b, c, d], u);
            }
        }
    }
    easing::ease(name, u).unwrap_or(u)
}

pub fn value(layer: &Layer, name: &str, t: f64, wrap: Wrap) -> Option<f64> {
    along(track(layer, name)?, t, wrap)
}

/// The value of one property's keys at `t`.
pub fn along(keys: &[Key], t: f64, wrap: Wrap) -> Option<f64> {
    let (a, b, u) = span(keys, t, wrap)?;
    Some(number(&a.value) + (number(&b.value) - number(&a.value)) * u)
}
