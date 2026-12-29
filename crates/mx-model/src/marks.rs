//! Markers, in and out points, and editing several clips or keyframes at once.
use crate::clips::{key_owner, locked, share_keys};
use crate::edit::{clip_shift, set_path, time};
use crate::{Command, Error, Format, LayerId, Project};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Keys closer than this are on the same frame.
const NEAR: f64 = 1.0 / 60.0;

fn p1<'a>(p: &'a Project, key: &str) -> Option<&'a Value> {
    p.rest.get("doc")?.get("p1")?.get(key)
}

fn check(p: &Project, at: f64) -> Result<(), Error> {
    if p.format != Format::Project {
        return Err(Error::Invalid("templates have no timeline"));
    }
    if at >= 0.0 && at <= p.length() + 1e-6 {
        Ok(())
    } else {
        Err(Error::Invalid("That time is outside the timeline."))
    }
}

impl Project {
    /// Marker times in seconds, in order.
    pub fn markers(&self) -> Vec<f64> {
        let list = p1(self, "markers").and_then(Value::as_array);
        list.into_iter().flatten().filter_map(|m| m["t"].as_f64()).collect()
    }

    /// The in and out points.
    pub fn in_out(&self) -> (Option<f64>, Option<f64>) {
        let at = |key| p1(self, "io").and_then(|io| io[key].as_f64());
        (at("in"), at("out"))
    }
}

/// Add a marker at this frame, or take away the one there.
pub(crate) fn marker(p: &Project, at: f64) -> Result<Vec<Command>, Error> {
    check(p, at)?;
    let at = (at * 30.0).round() / 30.0;
    let mut list = p1(p, "markers").and_then(Value::as_array).cloned().unwrap_or_default();
    let there = |m: &Value| m["t"].as_f64().is_some_and(|t| (t - at).abs() < NEAR);
    if list.iter().any(there) {
        list.retain(|m| !there(m));
    } else {
        list.push(json!({"t": time(at)?}));
        list.sort_by(|a, b| a["t"].as_f64().unwrap_or(0.0).total_cmp(&b["t"].as_f64().unwrap_or(0.0)));
    }
    Ok(vec![set_path(&["doc", "p1", "markers"], Some(Value::Array(list)))])
}

/// As the editor: a point that would cross the other one clears it.
pub(crate) fn in_out(p: &Project, mark_in: Option<f64>, mark_out: Option<f64>) -> Result<Vec<Command>, Error> {
    for at in [mark_in, mark_out].into_iter().flatten() {
        check(p, at)?;
    }
    if mark_in.zip(mark_out).is_some_and(|(a, b)| b <= a) {
        return Err(Error::Invalid("The out point must come after the in point."));
    }
    let value = |v: Option<f64>| v.map(|v| time(v).map(Value::Number)).transpose();
    let io = json!({"in": value(mark_in)?, "out": value(mark_out)?});
    Ok(vec![set_path(&["doc", "p1", "io"], Some(io))])
}

/// Move clips together, held back by the ends of the timeline and by the clips that stay on their tracks.
pub(crate) fn shift(p: &mut Project, undo: &mut Vec<Command>, ids: &[LayerId], by: f64) -> Result<(), Error> {
    let rows = p.rows();
    let going: BTreeSet<&LayerId> = ids.iter().collect();
    if going.iter().any(|id| locked(p, id)) {
        return Err(Error::Invalid("A selected clip is locked."));
    }
    let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
    for id in &going {
        let row = rows.get(*id).ok_or(Error::Invalid("the layer has no timeline row"))?;
        low = low.max(-row.start);
        high = high.min(p.length() - row.end);
        let track = p.track(id);
        for (other, o) in &rows {
            if going.contains(other) || p.layer(other).is_none() || p.track(other) != track {
                continue;
            }
            if o.end <= row.start + 1e-3 {
                low = low.max(o.end - row.start);
            } else if o.start >= row.end - 1e-3 {
                high = high.min(o.start - row.end);
            }
        }
    }
    let by = by.min(high).max(low);
    if by.is_finite() && by.abs() > 1e-6 {
        for id in going {
            // One at a time: each writes the whole table of rows, so it must see the moves before it.
            for command in clip_shift(p, id, by, false)? {
                undo.push(command.apply(p)?);
            }
        }
    }
    Ok(())
}

/// Move every keyframe on the frame at `from` to `to`, or with `None` delete them.
pub(crate) fn keys(p: &Project, id: &LayerId, from: f64, to: Option<f64>) -> Result<Vec<Command>, Error> {
    p.require(id)?;
    if locked(p, id) {
        return Err(Error::Invalid("The clip is locked."));
    }
    if let Some(to) = to {
        check(p, to)?;
    }
    let owner = key_owner(p, id);
    let mut table = p.require(&owner)?.keys.clone().unwrap_or_default();
    let mut found = false;
    for list in table.values_mut() {
        let on = |t: f64, at: f64| (t - at).abs() < NEAR;
        let seconds = |k: &crate::Key| k.time.as_f64().unwrap_or(0.0);
        let moving: Vec<_> = list.iter().filter(|k| on(seconds(k), from)).cloned().collect();
        if moving.is_empty() {
            continue;
        }
        found = true;
        list.retain(|k| !on(seconds(k), from));
        if let Some(to) = to {
            list.retain(|k| !on(seconds(k), to));
            for mut key in moving {
                key.time = time(to)?;
                list.push(key);
            }
            list.sort_by(|a, b| seconds(a).total_cmp(&seconds(b)));
        }
    }
    if !found {
        return Err(Error::Invalid("There is no keyframe there."));
    }
    Ok(share_keys(p, &owner, &table))
}
