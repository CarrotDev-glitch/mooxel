//! The timeline rows, and what trimming does to them. Follows the HTML editor's `trimToPlayhead`, `rippleTrim`,
//! edge dragging and `videoAfterTrim`.
use crate::{Command, Edit, Error, Format, LayerId, Project};
use serde_json::Value;
use std::collections::BTreeMap;

/// The shortest a clip can be trimmed to, in seconds.
pub const SHORTEST: f64 = 0.04;
/// Clips closer than this meet.
const EPS: f64 = 1e-3;

/// Seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub start: f64,
    pub end: f64,
}

/// What to do to a clip. The times are the playhead's, or where an edge was dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trim {
    /// `[`
    Start(f64),
    /// `]`
    End(f64),
    /// Q: a video or sound clip also closes the gap on its track. Others do as `[`.
    RippleStart(f64),
    /// W
    RippleEnd(f64),
    /// The left edge was dragged: held back by the clip before it and, for a video that does not loop, by its file.
    DragStart(f64),
    DragEnd(f64),
}

pub(crate) fn px(v: &Value) -> Option<f64> {
    v.as_str()?
        .trim()
        .trim_end_matches("px")
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
}

/// A setting the editor may keep as text.
pub(crate) fn setting(data: &Value, key: &str) -> Option<f64> {
    let v = &data[key];
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|v| v.is_finite())
}

impl Project {
    /// Seconds.
    pub fn length(&self) -> f64 {
        self.duration.as_ref().and_then(|d| d.as_f64()).unwrap_or(0.0)
    }

    /// The timeline rows. `row-bg` spans the whole duration. A layer without a row is always shown.
    pub fn rows(&self) -> BTreeMap<LayerId, Row> {
        let mut out = BTreeMap::new();
        if self.format != Format::Project {
            return out;
        }
        let Some(rows) = self.rest.get("doc").and_then(|d| d["state"]["c"].as_array()) else {
            return out;
        };
        let duration = self.length();
        let Some(full) = rows.iter().find(|r| r["id"] == "row-bg").and_then(|r| px(&r["width"])) else {
            return out;
        };
        if full <= 0.0 || duration <= 0.0 {
            return out;
        }
        for row in rows {
            let Some(id) = row["id"].as_str().and_then(|i| i.strip_prefix("row-")) else {
                continue;
            };
            if let (Some(left), Some(width)) = (px(&row["left"]), px(&row["width"])) {
                let clip = Row {
                    start: left / full * duration,
                    end: (left + width) / full * duration,
                };
                out.insert(LayerId(id.into()), clip);
            }
        }
        out
    }

    /// The `data` of a video or sound layer.
    pub(crate) fn av_data(&self, id: &LayerId) -> Option<&Value> {
        let media = self.layer(id)?.extra.get("media")?;
        matches!(media["kind"].as_str(), Some("video" | "audio")).then(|| &media["data"])
    }

    /// Clips split from one another share a track.
    fn track(&self, id: &LayerId) -> String {
        let split_from = self.data_attr(id, "segOf").ok().flatten().filter(|s| !s.is_empty());
        split_from.unwrap_or_else(|| id.0.clone())
    }

    /// The other clips on the track of `id`.
    fn beside(&self, id: &LayerId) -> Vec<(LayerId, Row)> {
        let track = self.track(id);
        let same = |other: &LayerId| other != id && self.layer(other).is_some() && self.track(other) == track;
        self.rows().into_iter().filter(|(other, _)| same(other)).collect()
    }

    /// How far the edges of a clip can be dragged. `source` is the length of its file, where known.
    pub fn drag_limits(&self, id: &LayerId, source: Option<f64>) -> Option<Row> {
        let row = *self.rows().get(id)?;
        let mut limit = Row {
            start: 0.0,
            end: self.length(),
        };
        for (_, other) in self.beside(id) {
            if other.end <= row.start + EPS {
                limit.start = limit.start.max(other.end);
            } else if other.start >= row.end - EPS {
                limit.end = limit.end.min(other.start);
            }
        }
        let data = self.av_data(id).filter(|d| d["vLoop"] == "0" && d["vFreeze"] != "1");
        if let (Some(data), Some(source)) = (data, source) {
            if let Some(anchor) = setting(data, "vAnchor") {
                let speed = setting(data, "vSpeed").filter(|s| *s != 0.0).unwrap_or(1.0);
                let trim_in = setting(data, "vIn").unwrap_or(0.0);
                limit.start = limit.start.max(anchor - trim_in / speed);
                limit.end = limit.end.min(anchor + (source - trim_in) / speed);
            }
        }
        Some(limit)
    }

    /// The command that does `trim`, or `None` if it would change nothing. `source` is the length of the clip's
    /// file, where known.
    pub fn trim(&self, id: &LayerId, trim: Trim, source: Option<f64>) -> Result<Option<Command>, Error> {
        const OUTSIDE: Error = Error::Invalid("Move the playhead inside the clip.");
        let row = *self
            .rows()
            .get(id)
            .ok_or(Error::Invalid("This layer has no clip on the timeline."))?;
        let limit = self.drag_limits(id, source).unwrap_or(row);
        let next = self
            .beside(id)
            .iter()
            .filter(|(_, o)| o.start >= row.end - EPS)
            .fold(self.length(), |end, (_, o)| end.min(o.start));
        let range = |start: f64, end: f64| {
            (start != row.start || end != row.end).then(|| {
                Command::Edit(Edit::ClipRange {
                    id: id.clone(),
                    start,
                    end,
                    source,
                })
            })
        };
        let shift = |id: &LayerId, by: f64| Command::Edit(Edit::ClipShift { id: id.clone(), by });
        let ripple = self.av_data(id).is_some();
        Ok(match trim {
            Trim::Start(t) if t < row.end - SHORTEST => range(t.max(0.0), row.end),
            Trim::End(t) if t > row.start + SHORTEST => range(row.start, t.min(next).max(row.start + SHORTEST)),
            Trim::Start(_) | Trim::End(_) => return Err(OUTSIDE),
            Trim::DragStart(t) => range(t.max(limit.start).min(row.end - SHORTEST).max(0.0), row.end),
            Trim::DragEnd(t) => range(row.start, t.min(limit.end).max(row.start + SHORTEST)),
            Trim::RippleStart(t) | Trim::RippleEnd(t) if !(t > row.start + SHORTEST && t < row.end - SHORTEST) => return Err(OUTSIDE),
            Trim::RippleStart(t) if !ripple => range(t, row.end),
            Trim::RippleEnd(t) if !ripple => range(row.start, t),
            Trim::RippleStart(t) => {
                let by = row.start - t;
                let mut all: Vec<Command> = range(t, row.end).into_iter().collect();
                all.push(shift(id, by));
                let later = self.beside(id).into_iter().filter(|(_, o)| o.start >= t - EPS);
                all.extend(later.map(|(other, _)| shift(&other, by)));
                Some(Command::Batch(all))
            }
            Trim::RippleEnd(t) => {
                let by = t - row.end;
                let mut all: Vec<Command> = range(row.start, t).into_iter().collect();
                let later = self.beside(id).into_iter().filter(|(_, o)| o.start >= row.end - 2.0 * EPS);
                all.extend(later.map(|(other, _)| shift(&other, by)));
                Some(Command::Batch(all))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, Layer, Session};
    use serde_json::json;

    /// id, start, end, media `data` (`None` for a picture) and what it was split from.
    type Spec<'a> = (&'a str, f64, f64, Option<Value>, Option<&'a str>);

    /// Layers over a 10 s project.
    fn project(layers: &[Spec]) -> Session {
        let mut rows = vec![json!({"id": "row-bg", "left": "0px", "width": "1000px"})];
        let mut list = Vec::new();
        for (id, start, end, data, split_from) in layers {
            rows.push(json!({"id": format!("row-{id}"), "left": format!("{}px", start * 100.0),
                "width": format!("{}px", (end - start) * 100.0)}));
            let mut extra = serde_json::Map::new();
            if let Some(data) = data {
                extra.insert("media".into(), json!({"kind": "video", "data": data}));
            }
            if let Some(from) = split_from {
                extra.insert("data".into(), json!({"segOf": from}));
            }
            let key = Key {
                time: 5.into(),
                value: 1.into(),
                ease: None,
                extra: Default::default(),
            };
            list.push(Layer {
                id: LayerId(id.to_string()),
                kind: None,
                name: None,
                keys: Some([("x".to_string(), vec![key])].into()),
                children: None,
                extra,
            });
        }
        let Value::Object(rest) = json!({"doc": {"state": {"c": rows}}}) else {
            unreachable!()
        };
        Session::new(Project {
            format: Format::Project,
            duration: Some(10.into()),
            layers: list,
            rest,
            imported_ids: Vec::new(),
        })
    }

    fn id(s: &str) -> LayerId {
        LayerId(s.into())
    }

    fn run(s: &mut Session, layer: &str, trim: Trim) {
        if let Some(command) = s.project().trim(&id(layer), trim, Some(20.0)).unwrap() {
            s.execute(command).unwrap();
        }
    }

    fn row(s: &Session, layer: &str) -> (f64, f64) {
        let r = s.project().rows()[&id(layer)];
        ((r.start * 1e6).round() / 1e6, (r.end * 1e6).round() / 1e6)
    }

    fn number(s: &Session, layer: &str, key: &str) -> f64 {
        setting(s.project().av_data(&id(layer)).unwrap(), key).unwrap()
    }

    fn key_time(s: &Session, layer: &str) -> f64 {
        s.project().layer(&id(layer)).unwrap().keys.as_ref().unwrap()["x"][0]
            .time
            .as_f64()
            .unwrap()
    }

    #[test]
    fn trimming_the_start_keeps_the_footage_in_place_and_undoes() {
        let mut s = project(&[("v", 2.0, 8.0, Some(json!({"vIn": "1", "vSpeed": "2"})), None)]);
        let before = s.project().clone();
        run(&mut s, "v", Trim::Start(3.0));
        assert_eq!(row(&s, "v"), (3.0, 8.0));
        // One second later on the timeline is two seconds into the file.
        assert_eq!((number(&s, "v", "vIn"), number(&s, "v", "vAnchor")), (3.0, 3.0));
        assert_eq!(number(&s, "v", "vOut"), 20.0);
        assert_eq!(key_time(&s, "v"), 5.0);
        s.undo().unwrap();
        assert_eq!(s.project(), &before);
        s.redo().unwrap();
        assert_eq!(row(&s, "v"), (3.0, 8.0));
    }

    #[test]
    fn trimming_the_end_sets_the_end_of_the_footage() {
        let mut s = project(&[("v", 2.0, 8.0, Some(json!({})), None)]);
        run(&mut s, "v", Trim::End(5.0));
        assert_eq!(row(&s, "v"), (2.0, 5.0));
        assert_eq!((number(&s, "v", "vOut"), number(&s, "v", "vAnchor")), (3.0, 2.0));
    }

    #[test]
    fn a_frozen_clip_holds_its_frame() {
        let mut s = project(&[("v", 2.0, 8.0, Some(json!({"vFreeze": "1", "vIn": "4"})), None)]);
        run(&mut s, "v", Trim::Start(3.0));
        assert_eq!((row(&s, "v"), number(&s, "v", "vIn")), ((3.0, 8.0), 4.0));
    }

    #[test]
    fn ripple_start_closes_the_gap_on_its_own_track_only() {
        let video = || Some(json!({}));
        let mut s = project(&[
            ("a", 1.0, 5.0, video(), None),
            ("b", 5.0, 8.0, video(), Some("a")),
            ("other", 5.0, 8.0, video(), None),
        ]);
        run(&mut s, "a", Trim::RippleStart(2.0));
        assert_eq!((row(&s, "a"), row(&s, "b"), row(&s, "other")), ((1.0, 4.0), (4.0, 7.0), (5.0, 8.0)));
        assert_eq!((number(&s, "a", "vIn"), number(&s, "a", "vAnchor")), (1.0, 1.0));
        assert_eq!((key_time(&s, "a"), key_time(&s, "b"), key_time(&s, "other")), (4.0, 4.0, 5.0));
        s.undo().unwrap();
        assert_eq!((row(&s, "a"), row(&s, "b"), key_time(&s, "b")), ((1.0, 5.0), (5.0, 8.0), 5.0));
    }

    #[test]
    fn ripple_end_pulls_the_next_clip_back() {
        let video = || Some(json!({}));
        let mut s = project(&[("a", 0.0, 5.0, video(), None), ("b", 5.0, 8.0, video(), Some("a"))]);
        run(&mut s, "a", Trim::RippleEnd(4.0));
        assert_eq!((row(&s, "a"), row(&s, "b")), ((0.0, 4.0), (4.0, 7.0)));
    }

    #[test]
    fn a_picture_leaves_the_gap() {
        let mut s = project(&[("p", 1.0, 5.0, None, None)]);
        run(&mut s, "p", Trim::RippleStart(2.0));
        assert_eq!((row(&s, "p"), key_time(&s, "p")), ((2.0, 5.0), 5.0));
    }

    #[test]
    fn edges_stop_at_neighbours_and_at_the_end_of_an_unlooped_file() {
        let video = || Some(json!({"vLoop": "0", "vAnchor": "4", "vIn": "1"}));
        let mut s = project(&[("a", 0.0, 3.0, None, None), ("b", 4.0, 6.0, video(), Some("a"))]);
        run(&mut s, "a", Trim::DragEnd(9.0));
        assert_eq!(row(&s, "a"), (0.0, 4.0));
        // The file starts one second before the anchor and, at 3 s long, ends two seconds after it.
        let limit = s.project().drag_limits(&id("b"), Some(3.0)).unwrap();
        assert_eq!((limit.start, limit.end), (4.0, 6.0));
    }

    #[test]
    fn a_playhead_outside_the_clip_is_refused_and_no_change_is_not_an_edit() {
        let s = project(&[("v", 2.0, 8.0, None, None)]);
        let p = s.project();
        assert!(p.trim(&id("v"), Trim::RippleStart(1.0), None).is_err());
        assert!(p.trim(&id("v"), Trim::End(2.0), None).is_err());
        assert_eq!(p.trim(&id("v"), Trim::Start(2.0), None), Ok(None));
        assert!(p.trim(&id("none"), Trim::Start(3.0), None).is_err());
    }
}
