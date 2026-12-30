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

/// Clips closer than this are neighbours at a cut.
const MEETS: f64 = 0.06;
/// The shortest that roll and slide leave a clip.
const LEFT: f64 = 0.1;

/// What to do to a clip. The times are the playhead's, or where something was dropped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trim {
    /// `[`
    Start(f64),
    /// `]`
    End(f64),
    /// Q: a video clip also closes the gap on its track. Others do as `[`.
    RippleStart(f64),
    /// W
    RippleEnd(f64),
    /// The left edge was dragged: held back by the clip before it and, for a video that does not loop, by its file.
    DragStart(f64),
    DragEnd(f64),
    /// The clip was dragged to start here. It takes its footage along but not its keyframes.
    Move(f64),
    /// Move the cut with the next clip, or else the one before, to here. The two together keep their length.
    Roll(f64),
    /// Show footage this many timeline seconds later, without moving the clip.
    Slip(f64),
    /// Move the clip this many seconds, its neighbours giving and taking up the room.
    Slide(f64),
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
    pub fn track(&self, id: &LayerId) -> String {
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

    /// Spare footage before and after a clip, in timeline seconds. Without a file it is endless.
    pub(crate) fn spare(&self, id: &LayerId, source: Option<f64>) -> (f64, f64) {
        let Some(data) = self.av_data(id) else {
            return (f64::INFINITY, f64::INFINITY);
        };
        let speed = setting(data, "vSpeed").filter(|s| *s != 0.0).unwrap_or(1.0);
        let trim_in = setting(data, "vIn").unwrap_or(0.0);
        let trim_out = setting(data, "vOut").filter(|b| *b > trim_in).or(source);
        let after = source.zip(trim_out).map_or(f64::INFINITY, |(d, out)| (d - out).max(0.0) / speed);
        (trim_in / speed, after)
    }

    /// The command that does `trim`, or `None` if it would change nothing. `source` gives the length of a
    /// layer's file, where known.
    pub fn trim(&self, id: &LayerId, trim: Trim, source: &dyn Fn(&LayerId) -> Option<f64>) -> Result<Option<Command>, Error> {
        let command = self.trim_any(id, trim, source)?;
        // A roll, slide or ripple also changes neighbours.
        if command.as_ref().is_some_and(|c| self.touches_locked(c)) {
            return Err(Error::Invalid("A clip this would change is locked."));
        }
        Ok(command)
    }

    pub(crate) fn touches_locked(&self, command: &Command) -> bool {
        match command {
            Command::Batch(all) => all.iter().any(|c| self.touches_locked(c)),
            Command::Edit(
                Edit::ClipRange { id, .. } | Edit::ClipShift { id, .. } | Edit::ClipSlip { id, .. } | Edit::MediaData { id, .. },
            ) => crate::clips::locked(self, id),
            _ => false,
        }
    }

    fn trim_any(&self, id: &LayerId, trim: Trim, source: &dyn Fn(&LayerId) -> Option<f64>) -> Result<Option<Command>, Error> {
        const OUTSIDE: Error = Error::Invalid("Move the playhead inside the clip.");
        let row = *self
            .rows()
            .get(id)
            .ok_or(Error::Invalid("This layer has no clip on the timeline."))?;
        if crate::clips::locked(self, id) {
            return Err(Error::Invalid("The clip is locked."));
        }
        let limit = self.drag_limits(id, source(id)).unwrap_or(row);
        let next = self
            .beside(id)
            .iter()
            .filter(|(_, o)| o.start >= row.end - EPS)
            .fold(self.length(), |end, (_, o)| end.min(o.start));
        let resize = |id: &LayerId, was: Row, start: f64, end: f64| {
            (start != was.start || end != was.end).then(|| {
                Command::Edit(Edit::ClipRange {
                    id: id.clone(),
                    start,
                    end,
                    source: source(id),
                })
            })
        };
        let range = |start: f64, end: f64| resize(id, row, start, end);
        let shift = |id: &LayerId, by: f64, keys: bool| Command::Edit(Edit::ClipShift { id: id.clone(), by, keys });
        // In a ripple, keyframes of video and sound go with their clip; others stay at the times they were set.
        let ripple_shift = |id: &LayerId, by: f64| shift(id, by, self.av_data(id).is_some());
        let video = self
            .layer(id)
            .and_then(|l| l.extra.get("media"))
            .is_some_and(|m| m["kind"] == "video");
        let beside = self.beside(id);
        // Clips meet edge to edge, or overlap where there is a transition between them.
        let set = |id: &LayerId, key: &str| {
            self.av_data(id)
                .and_then(|d| d[key].as_str())
                .is_some_and(|v| !v.is_empty() && v != "none")
        };
        let overlaps = |first: (&LayerId, Row), second: (&LayerId, Row)| {
            second.1.start > first.1.start
                && second.1.start < first.1.end
                && second.1.end > first.1.end
                && (set(first.0, "vTrOut") || set(second.0, "vTrIn"))
        };
        let before = beside
            .iter()
            .find(|(other, o)| (o.end - row.start).abs() < MEETS || overlaps((other, *o), (id, row)));
        let after = beside
            .iter()
            .find(|(other, o)| (o.start - row.end).abs() < MEETS || overlaps((id, row), (other, *o)));
        // Past its trimmed end a looping clip would start over instead of showing what follows.
        let unloop = |id: &LayerId| {
            self.av_data(id).map(|_| {
                Command::Edit(Edit::MediaData {
                    id: id.clone(),
                    key: "vLoop".into(),
                    value: Some("0".into()),
                })
            })
        };
        Ok(match trim {
            Trim::Start(t) if t < row.end - SHORTEST => range(t.max(0.0), row.end),
            Trim::End(t) if t > row.start + SHORTEST => range(row.start, t.min(next).max(row.start + SHORTEST)),
            Trim::Start(_) | Trim::End(_) => return Err(OUTSIDE),
            Trim::DragStart(t) => range(t.max(limit.start).min(row.end - SHORTEST).max(0.0), row.end),
            Trim::DragEnd(t) => range(row.start, t.min(limit.end).max(row.start + SHORTEST)),
            Trim::RippleStart(t) | Trim::RippleEnd(t) if !(t > row.start + SHORTEST && t < row.end - SHORTEST) => return Err(OUTSIDE),
            Trim::RippleStart(t) if !video => range(t, row.end),
            Trim::RippleEnd(t) if !video => range(row.start, t),
            Trim::RippleStart(t) => {
                let by = row.start - t;
                let mut all: Vec<Command> = range(t, row.end).into_iter().collect();
                all.push(ripple_shift(id, by));
                let later = beside.iter().filter(|(_, o)| o.start >= t - EPS);
                all.extend(later.map(|(other, _)| ripple_shift(other, by)));
                Some(Command::Batch(all))
            }
            Trim::RippleEnd(t) => {
                let by = t - row.end;
                let mut all: Vec<Command> = range(row.start, t).into_iter().collect();
                let later = beside.iter().filter(|(_, o)| o.start >= row.end - 2.0 * EPS);
                all.extend(later.map(|(other, _)| ripple_shift(other, by)));
                Some(Command::Batch(all))
            }
            Trim::Move(t) => {
                let length = row.end - row.start;
                let low = beside
                    .iter()
                    .filter(|(_, o)| o.end <= row.start + EPS)
                    .fold(0.0, |low: f64, (_, o)| low.max(o.end));
                let by = t.min(next - length).max(low) - row.start;
                (by.abs() > 1e-4).then(|| shift(id, by, false))
            }
            Trim::Roll(t) => {
                let ((a, ra), (b, rb)) = match (after, before) {
                    (Some((other, r)), _) => ((id, row), (other, *r)),
                    (None, Some((other, r))) => ((other, *r), (id, row)),
                    (None, None) => return Err(Error::Invalid("Roll needs a neighbouring clip with no gap.")),
                };
                // With a transition the cut is the middle of the overlap, which keeps its length.
                let half = ((ra.end - rb.start) / 2.0).max(0.0);
                let cut = ra.end - half;
                let low = (ra.start + LEFT + half).max(cut - self.spare(b, source(b)).0);
                let high = (rb.end - LEFT - half).min(cut + self.spare(a, source(a)).1);
                let to = t.min(high).max(low);
                if (to - cut).abs() < 1e-3 {
                    return Err(Error::Invalid("Move the playhead away from the cut to roll it."));
                }
                let mut all: Vec<Command> = unloop(a).filter(|_| to > cut).into_iter().collect();
                all.extend(resize(a, ra, ra.start, to + half));
                all.extend(resize(b, rb, to - half, rb.end));
                Some(Command::Batch(all))
            }
            Trim::Slip(by) => {
                let data = self.av_data(id).ok_or(Error::Invalid("Select a video or sound clip to slip."))?;
                let speed = setting(data, "vSpeed").filter(|s| *s != 0.0).unwrap_or(1.0);
                let file = source(id).filter(|d| d.is_finite() && *d > 0.0);
                let trim_in = setting(data, "vIn").unwrap_or(0.0);
                let trim_out = setting(data, "vOut")
                    .filter(|b| *b > trim_in)
                    .or(file)
                    .unwrap_or(trim_in + (row.end - row.start) * speed);
                let room = file.map_or(f64::INFINITY, |d| d - trim_out);
                let by = (by * speed).min(room).max(-trim_in);
                if by.abs() < 1e-6 {
                    return Err(Error::Invalid("No more footage to slip."));
                }
                Some(Command::Edit(Edit::ClipSlip {
                    id: id.clone(),
                    trim_in: trim_in + by,
                    trim_out: trim_out + by,
                }))
            }
            Trim::Slide(by) => {
                if before.is_none() && after.is_none() {
                    return Err(Error::Invalid("Slide needs a neighbouring clip with no gap."));
                }
                let mut by = by;
                if let Some((other, r)) = before {
                    by = by.min(self.spare(other, source(other)).1).max(-(r.end - r.start - LEFT));
                }
                if let Some((other, r)) = after {
                    by = by.min(r.end - r.start - LEFT).max(-self.spare(other, source(other)).0);
                }
                // A side with nothing next to it is held by the timeline and by any clip further off.
                if before.is_none() {
                    by = by.max(limit.start.min(row.start) - row.start);
                }
                if after.is_none() {
                    by = by.min(next - row.end);
                }
                if by.abs() < 1e-6 {
                    return Err(Error::Invalid("Slide limit reached."));
                }
                let mut all = Vec::new();
                if let Some((other, r)) = before {
                    all.extend(unloop(other).filter(|_| by > 0.0));
                    all.extend(resize(other, *r, r.start, r.end + by));
                }
                if let Some((other, r)) = after {
                    all.extend(resize(other, *r, r.start + by, r.end));
                }
                all.push(shift(id, by, true));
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
        if let Some(command) = s.project().trim(&id(layer), trim, &|_| Some(20.0)).unwrap() {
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
        assert!(p.trim(&id("v"), Trim::RippleStart(1.0), &|_| None).is_err());
        assert!(p.trim(&id("v"), Trim::End(2.0), &|_| None).is_err());
        assert_eq!(p.trim(&id("v"), Trim::Start(2.0), &|_| None), Ok(None));
        assert!(p.trim(&id("none"), Trim::Start(3.0), &|_| None).is_err());
    }

    fn why(s: &Session, layer: &str, trim: Trim) -> Error {
        s.project().trim(&id(layer), trim, &|_| Some(20.0)).unwrap_err()
    }

    /// Two video clips that meet at 5 s, the first with its footage from 0 and the second from 8.
    fn cut() -> Session {
        project(&[
            ("a", 1.0, 5.0, Some(json!({"vOut": "4"})), None),
            ("b", 5.0, 9.0, Some(json!({"vIn": "8", "vOut": "12"})), Some("a")),
        ])
    }

    #[test]
    fn a_moved_clip_takes_its_footage_and_stops_at_its_neighbours() {
        let mut s = project(&[
            ("a", 0.0, 2.0, None, None),
            ("v", 3.0, 5.0, Some(json!({})), Some("a")),
            ("c", 8.0, 9.0, None, Some("a")),
        ]);
        run(&mut s, "v", Trim::Move(7.0));
        assert_eq!((row(&s, "v"), number(&s, "v", "vAnchor")), ((6.0, 8.0), 6.0));
        assert_eq!(key_time(&s, "v"), 5.0);
        run(&mut s, "v", Trim::Move(0.0));
        assert_eq!(row(&s, "v"), (2.0, 4.0));
        s.undo().unwrap();
        s.undo().unwrap();
        assert_eq!(row(&s, "v"), (3.0, 5.0));
    }

    #[test]
    fn rolling_moves_the_cut_as_far_as_the_footage_goes() {
        let mut s = cut();
        let before = s.project().clone();
        run(&mut s, "a", Trim::Roll(6.0));
        assert_eq!((row(&s, "a"), row(&s, "b")), ((1.0, 6.0), (6.0, 9.0)));
        assert_eq!((number(&s, "a", "vOut"), number(&s, "b", "vIn")), (5.0, 9.0));
        assert_eq!(s.project().av_data(&id("a")).unwrap()["vLoop"], "0");
        s.undo().unwrap();
        assert_eq!(s.project(), &before);
        // Selected from the other side it is the same cut, and it stops a tenth of a second short.
        run(&mut s, "b", Trim::Roll(0.0));
        assert_eq!((row(&s, "a"), row(&s, "b")), ((1.0, 1.1), (1.1, 9.0)));
        assert!(matches!(why(&s, "b", Trim::Roll(1.1)), Error::Invalid(_)));
    }

    #[test]
    fn slipping_changes_the_footage_and_not_the_clip() {
        let data = json!({"vIn": "1", "vOut": "18", "vSpeed": "2"});
        let mut s = project(&[("v", 2.0, 6.0, Some(data), None)]);
        run(&mut s, "v", Trim::Slip(1.0));
        assert_eq!(
            (row(&s, "v"), number(&s, "v", "vIn"), number(&s, "v", "vOut")),
            ((2.0, 6.0), 3.0, 20.0)
        );
        assert_eq!(why(&s, "v", Trim::Slip(1.0)), Error::Invalid("No more footage to slip."));
        run(&mut s, "v", Trim::Slip(-9.0));
        assert_eq!((number(&s, "v", "vIn"), number(&s, "v", "vOut")), (0.0, 17.0));
    }

    #[test]
    fn sliding_keeps_the_clip_length_and_the_total() {
        let mut s = project(&[
            ("a", 0.0, 3.0, Some(json!({"vOut": "3"})), None),
            ("v", 3.0, 5.0, Some(json!({})), Some("a")),
            ("c", 5.0, 9.0, Some(json!({"vIn": "1", "vOut": "5"})), Some("a")),
        ]);
        run(&mut s, "v", Trim::Slide(0.5));
        assert_eq!((row(&s, "a"), row(&s, "v"), row(&s, "c")), ((0.0, 3.5), (3.5, 5.5), (5.5, 9.0)));
        assert_eq!((key_time(&s, "v"), number(&s, "c", "vIn")), (5.5, 1.5));
        // The last clip has only 1.5 s of footage before its start.
        run(&mut s, "v", Trim::Slide(-9.0));
        assert_eq!((row(&s, "v"), row(&s, "c")), ((2.0, 4.0), (4.0, 9.0)));
    }

    #[test]
    fn a_sound_clip_leaves_the_gap() {
        let mut s = project(&[("v", 1.0, 5.0, Some(json!({})), None)]);
        let Some(media) = s.project().layer(&id("v")).unwrap().extra.get("media").cloned() else {
            unreachable!()
        };
        let mut media = media;
        media["kind"] = json!("audio");
        let set = Command::SetField {
            id: id("v"),
            field: "media".into(),
            value: Some(media),
        };
        let mut p = s.project().clone();
        set.apply(&mut p).unwrap();
        s = Session::new(p);
        run(&mut s, "v", Trim::RippleStart(2.0));
        assert_eq!(row(&s, "v"), (2.0, 5.0));
    }

    #[test]
    fn a_transition_overlaps_the_two_clips_and_comes_off_again() {
        let mut s = project(&[
            ("a", 0.0, 4.0, Some(json!({"vIn": "1", "vOut": "5"})), None),
            ("b", 4.0, 8.0, Some(json!({"vIn": "2", "vOut": "6"})), None),
        ]);
        let source = |_: &LayerId| Some(20.0);
        let run = |s: &mut Session, name: Option<&str>| {
            let command = s.project().transition(&id("a"), true, name, 1.0, &source).unwrap();
            s.execute(command.unwrap()).unwrap();
        };
        run(&mut s, Some("fade"));
        assert_eq!((row(&s, "a"), row(&s, "b")), ((0.0, 4.5), (3.5, 8.0)));
        assert_eq!(s.project().av_data(&id("b")).unwrap()["vTrIn"], "fade");
        // A longer one replaces it, measured from the same cut.
        let command = s.project().transition(&id("b"), false, Some("fade"), 2.0, &source).unwrap();
        s.execute(command.unwrap()).unwrap();
        assert_eq!((row(&s, "a"), row(&s, "b")), ((0.0, 5.0), (3.0, 8.0)));
        run(&mut s, None);
        assert_eq!((row(&s, "a"), row(&s, "b")), ((0.0, 4.0), (4.0, 8.0)));
        assert!(s.project().av_data(&id("b")).unwrap().get("vTrIn").is_none());
    }

    #[test]
    fn a_roll_keeps_the_overlap_of_a_transition() {
        let a = json!({"vOut": "6", "vTrOut": "fade"});
        let b = json!({"vIn": "3", "vOut": "8"});
        let mut s = project(&[("a", 0.0, 6.0, Some(a), None), ("b", 4.0, 9.0, Some(b), Some("a"))]);
        run(&mut s, "a", Trim::Roll(6.0));
        assert_eq!((row(&s, "a"), row(&s, "b")), ((0.0, 7.0), (5.0, 9.0)));
    }

    #[test]
    fn a_clip_changes_track_only_where_there_is_room() {
        let clip = || Some(json!({}));
        let mut s = project(&[
            ("a", 0.0, 3.0, clip(), None),
            ("b", 5.0, 8.0, clip(), None),
            ("c", 2.0, 4.0, clip(), None),
        ]);
        let to = |id: &str, onto: Option<&str>| {
            Command::Edit(Edit::MoveToLane {
                id: LayerId(id.into()),
                onto: onto.map(|o| LayerId(o.into())),
            })
        };
        assert!(s.execute(to("c", Some("a"))).is_err());
        assert!(s.execute(to("b", Some("a"))).is_ok());
        assert_eq!(s.project().track(&id("b")), "a");
        // The clip the others were split from leaves: they stay together.
        assert!(s.execute(to("a", None)).is_ok());
        assert_eq!((s.project().track(&id("a")), s.project().track(&id("b"))), ("a".into(), "b".into()));
    }
}
