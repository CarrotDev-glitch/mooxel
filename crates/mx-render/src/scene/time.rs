//! Clip ranges, source time, fades and the dip to black that spans two clips.

use crate::{sample, transition};
use mx_model::{Format, Layer, LayerId, Project};
use serde_json::Value;
use std::collections::BTreeMap;

/// Seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub start: f64,
    pub end: f64,
}

/// What a two-clip dip does to one of them.
#[derive(Debug, Clone, Copy)]
pub struct Dip {
    pub brightness: f64,
    pub hidden: bool,
}

/// A number the editor may keep as text.
pub fn number(data: Option<&Value>, key: &str) -> Option<f64> {
    let v = data?.get(key)?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|v| v.is_finite())
}

/// The timeline rows. `row-bg` spans the whole duration. A layer without a row is always shown.
pub fn clips(project: &Project) -> BTreeMap<LayerId, Clip> {
    let mut out = BTreeMap::new();
    if project.format != Format::Project {
        return out;
    }
    let Some(rows) = project.rest.get("doc").and_then(|d| d["state"]["c"].as_array()) else {
        return out;
    };
    let px = |row: &Value, key: &str| row[key].as_str().and_then(crate::css::px);
    let duration = project.duration.as_ref().map_or(0.0, sample::number);
    let Some(full) = rows.iter().find(|r| r["id"] == "row-bg").and_then(|r| px(r, "width")) else {
        return out;
    };
    if full <= 0.0 || duration <= 0.0 {
        return out;
    }
    for row in rows {
        let Some(id) = row["id"].as_str().and_then(|i| i.strip_prefix("row-")) else {
            continue;
        };
        if let (Some(left), Some(width)) = (px(row, "left"), px(row, "width")) {
            let clip = Clip {
                start: left / full * duration,
                end: (left + width) / full * duration,
            };
            out.insert(LayerId(id.into()), clip);
        }
    }
    out
}

/// The time in the media file that shows at `t`. `duration` is the file's length, where known.
///
/// Follows the editor's `targetTime`: a clip repeats its trimmed range unless `vLoop` is "0", a frozen clip holds
/// `vIn`, and `vRev` or `vRamp` map the clip's own range onto the trimmed one.
pub fn source_time(data: Option<&Value>, clip: Option<Clip>, t: f64, duration: Option<f64>) -> f64 {
    let get = |k| number(data, k);
    let flag = |k: &str, v: &str| data.and_then(|d| d[k].as_str()) == Some(v);
    let trim_in = get("vIn").unwrap_or(0.0).max(0.0);
    if flag("vFreeze", "1") {
        return trim_in;
    }
    let duration = duration.filter(|d| d.is_finite() && *d > 0.0);
    // The end of the trimmed range: `vOut` if it is usable, else the end of the file.
    let trim_out = get("vOut")
        .filter(|b| *b > trim_in && duration.is_none_or(|d| *b <= d))
        .or(duration);
    let speed = get("vSpeed").filter(|v| *v != 0.0).unwrap_or(1.0);

    let ramp = data.and_then(|d| d["vRamp"].as_str()).filter(|s| !s.is_empty());
    let reverse = flag("vRev", "1");
    if let (true, Some(clip)) = (reverse || ramp.is_some(), clip) {
        let end = trim_out.unwrap_or(trim_in + 1.0);
        let length = (clip.end - clip.start).max(0.04);
        let u = ((t - clip.start) / length).clamp(0.0, 1.0);
        let mut f = match ramp {
            Some(points) => speed_ramp(points, u),
            None => (u * length * speed / (end - trim_in).max(0.04)).min(1.0),
        };
        if reverse {
            f = 1.0 - f;
        }
        return (trim_in + f * (end - trim_in)).clamp(trim_in, (end - 0.001).max(trim_in));
    }

    let anchor = get("vAnchor").unwrap_or_else(|| clip.map_or(0.0, |c| c.start));
    let x = (t - anchor).max(0.0) * speed;
    let Some(end) = trim_out else { return trim_in + x };
    let length = (end - trim_in).max(0.04);
    trim_in + if flag("vLoop", "0") { x.min(length - 0.001) } else { x % length }
}

/// The editor's speed ramp: a monotone cubic through `[position in clip, position in source]` points, all 0 to 1.
fn speed_ramp(text: &str, u: f64) -> f64 {
    let mut p: Vec<[f64; 2]> = serde_json::from_str::<Vec<Value>>(text)
        .unwrap_or_default()
        .iter()
        .filter_map(|v| Some([v[0].as_f64()?, v[1].as_f64()?]))
        .collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if p.len() < 2 {
        p = vec![[0.0, 0.0], [1.0, 1.0]];
    }
    let n = p.len();
    let d: Vec<f64> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(1e-6)).collect();
    let mut m = vec![d[0]; n];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            (m[i], m[i + 1]) = (0.0, 0.0);
            continue;
        }
        let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
        let h = a.hypot(b);
        if h > 3.0 {
            (m[i], m[i + 1]) = (3.0 * a / h * d[i], 3.0 * b / h * d[i]);
        }
    }
    let mut i = 0;
    while i < n - 2 && u > p[i + 1][0] {
        i += 1;
    }
    let h = (p[i + 1][0] - p[i][0]).max(1e-6);
    let t = (u - p[i][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    let y = (2.0 * t3 - 3.0 * t2 + 1.0) * p[i][1]
        + (t3 - 2.0 * t2 + t) * h * m[i]
        + (-2.0 * t3 + 3.0 * t2) * p[i + 1][1]
        + (t3 - t2) * h * m[i + 1];
    y.clamp(0.0, 1.0)
}

/// Opacity from the clip's fade in and out.
pub fn fade(data: Option<&Value>, clip: Option<Clip>, t: f64) -> f64 {
    let Some(clip) = clip else { return 1.0 };
    let mut out = 1.0f64;
    for (key, since) in [("vFadeIn", t - clip.start), ("vFadeOut", clip.end - t)] {
        if let Some(length) = number(data, key).filter(|v| *v > 0.0) {
            out = out.min(since / length);
        }
    }
    out.clamp(0.0, 1.0)
}

/// A transition running at `t`: its id, eased progress, side and settings.
pub struct Running<'a> {
    pub id: &'a str,
    pub progress: f64,
    pub side: f64,
    pub params: transition::Params,
}

pub fn transitions<'a>(data: Option<&'a Value>, clip: Option<Clip>, t: f64) -> Vec<Running<'a>> {
    let (Some(data), Some(clip)) = (data, clip) else {
        return Vec::new();
    };
    let ends = [
        ("vTrIn", "vTrDurIn", "vTrEIn", "vTrPIn", t - clip.start, 1.0),
        ("vTrOut", "vTrDurOut", "vTrEOut", "vTrPOut", clip.end - t, -1.0),
    ];
    ends.into_iter()
        .filter_map(|(id, duration, ease, params, since, side)| {
            let id = data[id].as_str().filter(|v| !v.is_empty() && *v != "none")?;
            let length = number(Some(data), duration)
                .filter(|v| *v > 0.0)
                .or_else(|| number(Some(data), "vTrDur").filter(|v| *v > 0.0))
                .unwrap_or(0.6);
            if since >= length {
                return None;
            }
            let set: Option<Value> = data[params].as_str().and_then(|s| serde_json::from_str(s).ok());
            let get = |k: &str, d: f64| number(set.as_ref(), k).unwrap_or(d);
            let d = transition::Params::default();
            Some(Running {
                id,
                progress: transition::ease(data[ease].as_str().unwrap_or("out"), (since / length).clamp(0.0, 1.0)),
                side,
                params: transition::Params {
                    a: get("a", d.a),
                    i: get("i", d.i),
                    s: get("s", d.s),
                    n: get("n", d.n).clamp(1.0, 64.0),
                },
            })
        })
        .collect()
}

/// A dip to black on a clip that starts over another passes through both: the old clip goes to black, then the
/// new one comes up from black. The HTML editor only dips the new clip.
pub fn dips(order: &[&Layer], clips: &BTreeMap<LayerId, Clip>, t: f64) -> BTreeMap<LayerId, Dip> {
    let mut out = BTreeMap::new();
    for (i, layer) in order.iter().enumerate() {
        let data = layer.extra.get("media").and_then(|m| m.get("data"));
        let clip = clips.get(&layer.id).copied();
        let Some(running) = transitions(data, clip, t).into_iter().find(|r| r.id == "dip" && r.side > 0.0) else {
            continue;
        };
        let Some(start) = clip.map(|c| c.start) else { continue };
        let below: Vec<&&Layer> = order[..i]
            .iter()
            .filter(|l| l.extra.contains_key("media"))
            .filter(|l| clips.get(&l.id).is_some_and(|c| c.start < start && c.end > start && t <= c.end))
            .collect();
        if below.is_empty() || t < start {
            continue;
        }
        let x = running.progress;
        out.insert(
            layer.id.clone(),
            Dip {
                brightness: (2.0 * x - 1.0).max(0.0),
                hidden: x < 0.5,
            },
        );
        for l in below {
            out.insert(
                l.id.clone(),
                Dip {
                    brightness: (1.0 - 2.0 * x).max(0.0),
                    hidden: false,
                },
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(data: Value, t: f64, duration: Option<f64>) -> f64 {
        source_time(Some(&data), Some(Clip { start: 2.0, end: 10.0 }), t, duration)
    }

    #[test]
    fn source_time_follows_the_editor() {
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        // Loops unless told not to.
        close(at(json!({"vIn": "1", "vOut": "4"}), 7.0, None), 3.0);
        close(at(json!({"vIn": "1", "vOut": "4", "vLoop": "0"}), 7.0, None), 3.999);
        // The file's length ends the range where vOut does not.
        close(at(json!({}), 7.0, Some(2.0)), 1.0);
        close(at(json!({"vOut": "9"}), 7.0, Some(2.0)), 1.0);
        // Before the anchor the clip holds its first trimmed frame.
        close(at(json!({"vIn": "1", "vAnchor": "4"}), 3.0, None), 1.0);
        close(at(json!({"vIn": "1.5", "vOut": "1.55", "vFreeze": "1"}), 8.0, None), 1.5);
        // Reversed, half way through the clip: 4 s of an 8 s range.
        close(at(json!({"vRev": "1", "vOut": "8"}), 6.0, None), 4.0);
        // A straight ramp is the identity; an eased one starts slower.
        close(at(json!({"vRamp": "[[0,0],[1,1]]", "vOut": "8"}), 4.0, None), 2.0);
        assert!(at(json!({"vRamp": "[[0,0],[0.5,0.2],[1,1]]", "vOut": "8"}), 4.0, None) < 2.0);
    }
}
