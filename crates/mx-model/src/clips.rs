//! Split, delete and duplicate of timeline clips. Follows the HTML editor's `splitClip`, `deleteClips`,
//! `duplicateClips` and `dupKeysInto`.
//!
//! Each step is applied at once, so that the next one sees it, and its inverse is recorded in `undo`.
use crate::easing::Wrap;
use crate::edit::{media_data, row_write, set_path, text, time};
use crate::timeline::{px, setting};
use crate::{sample, Command, Error, Key, Layer, LayerId, Project, Row, SHORTEST};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Times closer than this are the same.
const EPS: f64 = 1e-3;
/// Keys closer than this are the same key.
const FRAME: f64 = 1.0 / 60.0;
const BACKGROUND: &str = "el-bg";

fn run(p: &mut Project, undo: &mut Vec<Command>, commands: Vec<Command>) -> Result<(), Error> {
    undo.push(Command::Batch(commands).apply(p)?);
    Ok(())
}

/// A member of `data`, which holds `segOf` and `segSt`.
fn data<'a>(p: &'a Project, id: &LayerId, key: &str) -> Option<&'a str> {
    p.layer(id)?.extra.get("data")?.get(key)?.as_str().filter(|s| !s.is_empty())
}

/// The clip whose keyframes this one shows. Parts of a split clip share one set.
pub(crate) fn key_owner(p: &Project, id: &LayerId) -> LayerId {
    let exists = |key| data(p, id, key).map(|s| LayerId(s.into())).filter(|i| p.layer(i).is_some());
    exists("segSt").or_else(|| exists("segOf")).unwrap_or_else(|| id.clone())
}

/// Give every clip that shows the keyframes of `owner` the same ones.
pub(crate) fn share_keys(p: &Project, owner: &LayerId, keys: &BTreeMap<String, Vec<Key>>) -> Vec<Command> {
    let sharing = p.ids().into_iter().filter(|i| key_owner(p, i) == *owner);
    sharing
        .flat_map(|id| {
            keys.iter().map(move |(prop, keys)| Command::SetKeys {
                id: id.clone(),
                prop: prop.clone(),
                keys: Some(keys.clone()),
            })
        })
        .collect()
}

fn flagged(p: &Project, id: &LayerId) -> bool {
    p.layer(id).is_some_and(|l| l.extra.get("cls") == Some(&Value::Bool(true))) || crate::headers::panel_flag(p, &id.0, "locked", true)
}

/// Locked itself or, for sound, through the first clip of its track.
pub(crate) fn locked(p: &Project, id: &LayerId) -> bool {
    let sound = p.av_data(id).is_some() && p.layer(id).is_some_and(|l| l.extra["media"]["kind"] == "audio");
    flagged(p, id) || (sound && flagged(p, &LayerId(p.track(id))))
}

fn new_id(p: &Project) -> LayerId {
    let used = p.ids().into_iter().chain(p.imported_ids.iter().cloned());
    let last = used.filter_map(|i| i.0.strip_prefix("el-new-")?.parse::<u64>().ok()).max();
    LayerId(format!("el-new-{}", last.map_or(1, |n| n.saturating_add(1))))
}

/// Next to every reference to `from` in the document, add the same for `to`: `from`, `prefix:from`,
/// `row-from` and list items. The counterpart of what export removes for deleted layers.
fn copy_refs(v: &mut Value, from: &str, to: &str) {
    let renamed = |s: &str| -> Option<String> {
        if s == from {
            return Some(to.into());
        }
        if s.strip_prefix("row-") == Some(from) {
            return Some(format!("row-{to}"));
        }
        let (prefix, id) = s.rsplit_once(':')?;
        (id == from).then(|| format!("{prefix}:{to}"))
    };
    let as_copy = |mut v: Value| {
        if let Some(id) = v.get("id").and_then(Value::as_str).and_then(renamed) {
            v["id"] = json!(id);
        }
        v
    };
    match v {
        Value::Object(m) => {
            m.values_mut().for_each(|x| copy_refs(x, from, to));
            let added: Vec<(String, Value)> = m.iter().filter_map(|(k, v)| Some((renamed(k)?, as_copy(v.clone())))).collect();
            m.extend(added);
        }
        Value::Array(a) => {
            let mut i = 0;
            while i < a.len() {
                if let Some(s) = a[i].as_str().and_then(renamed) {
                    a.insert(i + 1, json!(s));
                    i += 1;
                } else if a[i].get("id").and_then(Value::as_str).and_then(renamed).is_some() {
                    let copy = as_copy(a[i].clone());
                    a.insert(i + 1, copy);
                    i += 1;
                } else {
                    copy_refs(&mut a[i], from, to);
                }
                i += 1;
            }
        }
        _ => {}
    }
}

fn drop_refs(v: &mut Value, gone: &str) {
    let hit = |s: &str| s == gone || s.strip_prefix("row-") == Some(gone) || s.rsplit_once(':').is_some_and(|(_, id)| id == gone);
    match v {
        Value::Object(m) => {
            m.retain(|k, _| !hit(k));
            m.values_mut().for_each(|x| drop_refs(x, gone));
        }
        Value::Array(a) => {
            a.retain(|x| !x.as_str().or_else(|| x.get("id").and_then(Value::as_str)).is_some_and(hit));
            a.iter_mut().for_each(|x| drop_refs(x, gone));
        }
        _ => {}
    }
}

/// Change `doc.state` and `doc.p1`.
fn rewrite_doc(p: &mut Project, undo: &mut Vec<Command>, change: impl Fn(&mut Value)) -> Result<(), Error> {
    let mut writes = Vec::new();
    for section in ["state", "p1"] {
        if let Some(mut value) = p.rest.get("doc").and_then(|d| d.get(section)).cloned() {
            change(&mut value);
            writes.push(set_path(&["doc", section], Some(value)));
        }
    }
    run(p, undo, writes)
}

/// Video and sound only, onto a track of the same kind with room at the clip's time.
pub(crate) fn move_to_lane(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, onto: Option<&LayerId>) -> Result<(), Error> {
    let locked = |p: &Project, id: &LayerId| crate::headers::panel_flag(p, &id.0, "locked", true);
    let kind = |p: &Project, id: &LayerId| p.layer(id).and_then(|l| l.extra.get("media")).map(|m| m["kind"].clone());
    let rows = p.rows();
    let row = *rows.get(id).ok_or(Error::Invalid("This clip cannot change track."))?;
    let from = p.track(id);
    let to = onto.map(|o| p.track(o));
    if locked(p, id) || onto.is_some_and(|o| locked(p, o)) {
        return Err(Error::Invalid("The track is locked."));
    }
    if to.as_ref() == Some(&from) {
        return Ok(());
    }
    if let Some(onto) = onto {
        let own = kind(p, id).filter(|k| k == "video" || k == "audio");
        if own.is_none() || own != kind(p, onto) {
            return Err(Error::Invalid("Only video or sound can move to a track of its own kind."));
        }
        let taken = rows.iter().any(|(other, o)| {
            other != id && p.layer(other).is_some() && Some(p.track(other)) == to && o.start < row.end - 0.001 && o.end > row.start + 0.001
        });
        if taken {
            return Err(Error::Invalid("There is no room on that track."));
        }
    }
    // Clips split from this one stay where they are, under the first of them.
    let followers: Vec<LayerId> = rows
        .keys()
        .filter(|other| *other != id && p.layer(other).is_some() && p.track(other) == id.0)
        .cloned()
        .collect();
    let root = to.map(LayerId);
    if root.is_none() && from == id.0 && followers.is_empty() {
        return Err(Error::Invalid("The clip already has a track of its own."));
    }
    if let Some(first) = followers.first() {
        set_segment(p, undo, first, None)?;
        for other in &followers[1..] {
            set_segment(p, undo, other, Some(first))?;
        }
    }
    set_segment(p, undo, id, root.as_ref())
}

/// Set `segOf` and `mfOp` where the editor keeps them.
fn set_segment(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, seg_of: Option<&LayerId>) -> Result<(), Error> {
    let mut map = match p.require(id)?.extra.get("data") {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };
    match seg_of {
        Some(root) => drop(map.insert("segOf".into(), json!(root.0))),
        None => drop(map.remove("segOf")),
    }
    map.insert("mfOp".into(), json!("1"));
    let mut writes = vec![Command::SetField {
        id: id.clone(),
        field: "data".into(),
        value: Some(Value::Object(map)),
    }];
    if p.state("v", &LayerId("d".into())).and_then(|d| d.get(&id.0)).is_some() {
        let at = |key| ["doc", "state", "v", "d", &id.0, key];
        writes.push(set_path(&at("s"), Some(seg_of.map_or(Value::Null, |r| json!(r.0)))));
        writes.push(set_path(&at("op"), Some(json!("1"))));
    }
    run(p, undo, writes)
}

/// A copy of a clip, above it, with its row and settings. It is not yet part of the track.
fn duplicate_layer(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId) -> Result<LayerId, Error> {
    let index = p
        .layers
        .iter()
        .position(|l| &l.id == id)
        .ok_or_else(|| Error::NoSuchLayer(id.clone()))?;
    let to = new_id(p);
    let mut layer: Layer = p.layers[index].clone();
    layer.id = to.clone();
    layer.name = layer.name.map(|n| n.strip_suffix(" Copy").unwrap_or(&n).to_string());
    let add = Command::AddLayer {
        parent: None,
        index: index + 1,
        layer: Box::new(layer),
    };
    run(p, undo, vec![add])?;
    rewrite_doc(p, undo, |doc| {
        copy_refs(doc, &id.0, &to.0);
        let lists = doc.pointer_mut("/t/k").and_then(Value::as_object_mut);
        for list in lists.into_iter().flat_map(Map::values_mut).filter_map(Value::as_array_mut) {
            let find = |x: &str| list.iter().position(|v| v == x);
            if let (Some(a), Some(b)) = (find(&id.0), find(&to.0)) {
                if a < b {
                    list.swap(a, b);
                }
            }
        }
    })?;
    // The editor deletes layers that `state.v` does not list.
    let listed = p.state("v", &LayerId("d".into())).is_some();
    if listed && p.state("v", &LayerId("d".into())).and_then(|d| d.get(&to.0)).is_none() {
        let mut ids = p.rest["doc"]["state"]["v"]["ids"].as_array().cloned().unwrap_or_default();
        ids.push(json!(to.0));
        let entry = json!({"m": {}, "s": null, "op": "1", "r": null});
        run(
            p,
            undo,
            vec![
                set_path(&["doc", "state", "v", "d", &to.0], Some(entry)),
                set_path(&["doc", "state", "v", "ids"], Some(Value::Array(ids))),
            ],
        )?;
    }
    Ok(to)
}

fn row_of(p: &Project, id: &LayerId) -> Result<Row, Error> {
    p.layer(id)
        .and_then(|_| p.rows().get(id).copied())
        .ok_or(Error::Invalid("the layer has no timeline row"))
}

fn inside(row: Row, at: f64) -> bool {
    at > row.start + SHORTEST && at < row.end - SHORTEST
}

/// With no `ids`, every clip under `at` except the background is split.
pub(crate) fn split(p: &mut Project, undo: &mut Vec<Command>, ids: &[LayerId], at: f64) -> Result<(), Error> {
    let rows = p.rows();
    let wanted: Vec<LayerId> = if ids.is_empty() {
        let all = p.layers.iter().map(|l| l.id.clone());
        all.filter(|i| i.0 != BACKGROUND && !locked(p, i) && rows.get(i).is_some_and(|r| inside(*r, at)))
            .collect()
    } else {
        ids.to_vec()
    };
    let mut made = false;
    for id in &wanted {
        let row = row_of(p, id)?;
        if !inside(row, at) {
            continue;
        }
        if locked(p, id) {
            let sound = p
                .layer(id)
                .is_some_and(|l| l.extra.get("media").is_some_and(|m| m["kind"] == "audio"));
            return Err(Error::Invalid(if sound { "The track is locked." } else { "The clip is locked." }));
        }
        let footage = p.av_data(id).filter(|d| d["vFreeze"] != "1").map(|d| {
            let speed = setting(d, "vSpeed").filter(|s| *s != 0.0).unwrap_or(1.0);
            let anchor = setting(d, "vAnchor").unwrap_or(row.start);
            let trim_in = setting(d, "vIn").unwrap_or(0.0);
            (trim_in, trim_in + (at - anchor).max(0.0) * speed)
        });
        let root = LayerId(p.track(id));
        let copy = duplicate_layer(p, undo, id)?;
        set_segment(p, undo, &copy, Some(&root))?;
        if let Some((trim_in, middle)) = footage {
            let first = [
                ("vOut", Some(text(middle.max(trim_in + 0.05)))),
                ("vFadeOut", None),
                ("vTrOut", None),
            ];
            run(p, undo, media_data(p, id, &first)?)?;
            let second = [
                ("vIn", Some(text(middle))),
                ("vAnchor", Some(text(at))),
                ("vFadeIn", None),
                ("vTrIn", None),
            ];
            run(p, undo, media_data(p, &copy, &second)?)?;
        }
        let first = row_write(p, id, Row { start: row.start, end: at })?;
        run(p, undo, vec![first])?;
        let second = row_write(p, &copy, Row { start: at, end: row.end })?;
        run(p, undo, vec![second])?;
        made = true;
    }
    if made {
        Ok(())
    } else {
        Err(Error::Invalid("Move the playhead inside a clip to split it."))
    }
}

/// Locked clips stay. With `ripple`, everything later moves up to close the gaps.
pub(crate) fn delete(p: &mut Project, undo: &mut Vec<Command>, ids: &[LayerId], ripple: bool) -> Result<(), Error> {
    for id in ids {
        p.require(id)?;
    }
    let going: BTreeSet<LayerId> = ids.iter().filter(|i| !locked(p, i)).cloned().collect();
    if going.is_empty() {
        return Err(Error::Invalid("Locked clips cannot be deleted."));
    }
    let rows = p.rows();
    let mut gaps: Vec<Row> = going.iter().filter_map(|i| rows.get(i).copied()).collect();
    gaps.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<Row> = Vec::new();
    for gap in gaps {
        match merged.last_mut().filter(|m| gap.start <= m.end + EPS) {
            Some(m) => m.end = m.end.max(gap.end),
            None => merged.push(gap),
        }
    }
    for id in &going {
        // The rest of a track whose first clip goes is regrouped under its next one.
        let rest: Vec<LayerId> = p
            .ids()
            .into_iter()
            .filter(|i| !going.contains(i) && data(p, i, "segOf") == Some(&id.0))
            .collect();
        if let Some((head, others)) = rest.split_first() {
            set_segment(p, undo, head, None)?;
            for other in others {
                set_segment(p, undo, other, Some(head))?;
            }
        }
        rewrite_doc(p, undo, |doc| drop_refs(doc, &id.0))?;
        run(p, undo, vec![Command::RemoveLayer { id: id.clone() }])?;
    }
    for gap in merged.iter().rev().filter(|_| ripple) {
        let by = gap.start - gap.end;
        let later: Vec<LayerId> = p
            .rows()
            .into_iter()
            .filter(|(i, r)| p.layer(i).is_some() && r.start >= gap.end - EPS)
            .map(|(i, _)| i)
            .collect();
        for id in later {
            let shift = crate::edit::clip_shift(p, &id, by, false)?;
            run(p, undo, shift)?;
            // Keys that parts of a split clip share move once, with the part that owns them.
            if key_owner(p, &id) == id {
                let mut table = p.require(&id)?.keys.clone().unwrap_or_default();
                for key in table.values_mut().flatten() {
                    key.time = time(key.time.as_f64().ok_or(Error::Invalid("key time"))? + by)?;
                }
                let writes = share_keys(p, &id, &table);
                run(p, undo, writes)?;
            }
        }
    }
    Ok(())
}

/// Copy the keys of the clip at `range` by `shift`, adding keys at its edges so that the copy moves the same way.
fn repeat_keys(keys: &[Key], range: Row, shift: f64, tag: &str) -> Result<Vec<Key>, Error> {
    let at = |k: &Key| sample::number(&k.time);
    let inner: Vec<Key> = keys
        .iter()
        .filter(|k| at(k) >= range.start - EPS && at(k) <= range.end + EPS)
        .cloned()
        .collect();
    let (Some(first), Some(last)) = (inner.first(), inner.last()) else {
        return Ok(keys.to_vec());
    };
    let value = |t: f64| -> Result<serde_json::Number, Error> {
        let v = sample::along(keys, t, Wrap::Clamp).ok_or(Error::Invalid("key value"))?;
        serde_json::Number::from_f64(v).ok_or(Error::Invalid("key value"))
    };
    let new_key = |from: &Key, t: f64, v: serde_json::Number| -> Result<Key, Error> {
        let mut key = from.clone();
        key.time = time(t)?;
        key.value = v;
        if let Some(Value::String(id)) = key.extra.get_mut("id") {
            id.push_str(tag);
        }
        Ok(key)
    };
    let mut add = Vec::new();
    for k in &inner {
        add.push(new_key(k, at(k) + shift, k.value.clone())?);
    }
    let mut out = keys.to_vec();
    if at(first) > range.start + EPS {
        add.push(new_key(first, range.start + shift, value(range.start)?)?);
    }
    if at(last) < range.end - EPS && !keys.iter().any(|k| at(k) > range.end + EPS) {
        // hold the last value up to the end of the clip
        let held = (at(last) + FRAME).max(range.end - FRAME);
        out.push(new_key(last, held, value(range.end)?)?);
    }
    for key in add {
        out.retain(|k| (at(k) - at(&key)).abs() >= FRAME);
        out.push(key);
    }
    out.sort_by(|a, b| at(a).total_cmp(&at(b)));
    Ok(out)
}

/// Change the length of the project. Clips keep their times; pictures that ran to the end still do.
fn lengthen(p: &mut Project, undo: &mut Vec<Command>, to: f64, keep: &BTreeSet<LayerId>) -> Result<(), Error> {
    if to > 600.0 {
        return Err(Error::Invalid("The timeline cannot be longer than 10 minutes."));
    }
    let (rows, old) = (p.rows(), p.length());
    let seconds = Some(time(to)?);
    run(p, undo, vec![Command::SetDuration { seconds }])?;
    // The editor's rows are in pixels at a fixed number per second, so the full row gets wider.
    let mut all = p
        .rest
        .get("doc")
        .and_then(|d| d["state"]["c"].as_array())
        .cloned()
        .unwrap_or_default();
    if let Some(full) = all.iter_mut().find(|r| r["id"] == "row-bg") {
        let width = px(&full["width"]).ok_or(Error::Invalid("the layer has no timeline row"))?;
        full["width"] = json!(format!("{}px", text(width * to / old)));
        run(p, undo, vec![set_path(&["doc", "state", "c"], Some(Value::Array(all)))])?;
    }
    for (id, mut row) in rows {
        if p.layer(&id).is_none() {
            continue;
        }
        if (row.end - old).abs() < EPS && !keep.contains(&id) && p.av_data(&id).is_none() {
            row.end = to;
        }
        let write = row_write(p, &id, row)?;
        run(p, undo, vec![write])?;
    }
    Ok(())
}

/// Copies go after the latest end among `ids`, each on the track of its source.
pub(crate) fn duplicate(p: &mut Project, undo: &mut Vec<Command>, ids: &[LayerId]) -> Result<(), Error> {
    let sources = ids
        .iter()
        .map(|i| Ok((i.clone(), row_of(p, i)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    let end = sources.iter().map(|(_, r)| r.end).fold(f64::NEG_INFINITY, f64::max);
    let start = sources.iter().map(|(_, r)| r.start).fold(f64::INFINITY, f64::min);
    if !end.is_finite() {
        return Err(Error::Invalid("Select a clip to duplicate."));
    }
    let shift = end - start;
    let need = sources.iter().map(|(_, r)| r.end + shift).fold(0.0, f64::max);
    if need > p.length() + EPS {
        let keep = sources.iter().map(|(i, _)| i.clone()).collect();
        lengthen(p, undo, (need * 100.0 - 1e-6).ceil() / 100.0, &keep)?;
    }
    for (id, row) in sources {
        let root = LayerId(p.track(&id));
        let owner = key_owner(p, &id);
        let anchor = p.av_data(&id).map(|d| setting(d, "vAnchor").unwrap_or(row.start));
        let copy = duplicate_layer(p, undo, &id)?;
        set_segment(p, undo, &copy, Some(&root))?;
        if let Some(anchor) = anchor {
            run(p, undo, media_data(p, &copy, &[("vAnchor", Some(text(anchor + shift)))])?)?;
        }
        let write = row_write(
            p,
            &copy,
            Row {
                start: row.start + shift,
                end: row.end + shift,
            },
        )?;
        run(p, undo, vec![write])?;
        let mut table = p.require(&owner)?.keys.clone().unwrap_or_default();
        for keys in table.values_mut() {
            *keys = repeat_keys(keys, row, shift, &copy.0)?;
        }
        let writes = share_keys(p, &owner, &table);
        run(p, undo, writes)?;
    }
    Ok(())
}
