use crate::rects::Rect;
use serde_json::Value;

pub fn template_at(t: f64, doc: &Value, width: u32, height: u32) -> Result<Vec<Rect>, String> {
    if doc["bg"]["mode"] != "transparent" {
        return Err("only transparent backgrounds are resolved".into());
    }
    let size = [width as f32, height as f32];
    let layers = doc["layers"].as_array().ok_or("no layers")?;
    layers.iter().map(|l| layer(t, l, size)).collect()
}

fn layer(t: f64, l: &Value, size: [f32; 2]) -> Result<Rect, String> {
    let plain = |key: &str, none: &str| l["style"][key].is_null() || l["style"][key] == none;
    if l["type"] != "rectangle"
        || !plain("borderRadius", "0px")
        || !plain("boxShadow", "none")
        || !l["path"].is_null()
        || !l["stroke"].is_null()
    {
        return Err("only plain rectangles are resolved".into());
    }
    if let Some(keys) = l["keys"].as_object() {
        if keys.keys().any(|k| k != "posX" && k != "posY") {
            return Err("only position keys are resolved".into());
        }
    }
    let num = |key: &str| l["box"][key].as_f64().ok_or(format!("missing box.{key}"));
    let mut pos = [num("x")?, num("y")?];
    for (value, name) in pos.iter_mut().zip(["posX", "posY"]) {
        if let Some(track) = l["keys"][name].as_array() {
            *value = sample(t, track)? / 100.0;
        }
    }
    let half = [num("w")? as f32 * size[0] / 2.0, num("h")? as f32 * size[1] / 2.0];
    Ok(Rect {
        center: [pos[0] as f32 * size[0] + half[0], pos[1] as f32 * size[1] + half[1]],
        half,
        radians: 0.0,
        color: hex(l["style"]["background"].as_str().ok_or("no background")?)?,
    })
}

fn hex(s: &str) -> Result<[f32; 4], String> {
    let digits = s
        .strip_prefix('#')
        .filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(format!("unsupported colour: {s}"))?;
    let n = u32::from_str_radix(digits, 16).map_err(|e| e.to_string())?;
    let [_, r, g, b] = n.to_be_bytes().map(|c| f32::from(c) / 255.0);
    Ok([r, g, b, 1.0])
}

fn sample(t: f64, track: &[Value]) -> Result<f64, String> {
    let mut keys = Vec::new();
    for k in track {
        match (k[0].as_f64(), k[1].as_f64(), k[2].as_str()) {
            (Some(time), Some(value), Some(ease)) => keys.push((time, value, ease)),
            _ => return Err("bad keyframe".into()),
        }
    }
    let first = keys.first().ok_or("empty track")?;
    if t <= first.0 {
        return Ok(first.1);
    }
    for pair in keys.windows(2) {
        let ((t0, v0, ease), (t1, v1, _)) = (pair[0], pair[1]);
        if t < t1 {
            let u = (t - t0) / (t1 - t0);
            let e = match ease {
                "linear" => u,
                "cubic-inout" => bezier([0.65, 0.0, 0.35, 1.0], u),
                other => return Err(format!("unsupported easing: {other}")),
            };
            return Ok(v0 + (v1 - v0) * e);
        }
    }
    Ok(keys[keys.len() - 1].1)
}

fn bezier([x1, y1, x2, y2]: [f64; 4], x: f64) -> f64 {
    let at = |a: f64, b: f64, s: f64| {
        let r = 1.0 - s;
        3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if at(x1, x2, mid) < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    at(y1, y2, (low + high) / 2.0)
}
