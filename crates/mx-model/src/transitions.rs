//! Transitions at a cut, as `addTransition`, `trPlan` and `trUnwind` in the HTML editor do them: the two clips
//! are stretched over each other by half the length each side, and the upper one carries the transition.

use crate::{Command, Edit, Error, LayerId, Project, Row};

/// Clips closer than this meet.
const MEETS: f64 = 0.06;

impl Project {
    /// Put `name` on a cut of `id`, or take it off with `None`. `at_end` says which cut is preferred; the other
    /// is used when there is no neighbour on that side. `source` gives the length of a clip's file.
    pub fn transition(
        &self,
        id: &LayerId,
        at_end: bool,
        name: Option<&str>,
        length: f64,
        source: &dyn Fn(&LayerId) -> Option<f64>,
    ) -> Result<Option<Command>, Error> {
        let rows = self.rows();
        let video = |id: &LayerId| {
            self.layer(id)
                .and_then(|l| l.extra.get("media"))
                .is_some_and(|m| m["kind"] == "video")
        };
        if !video(id) {
            return Err(Error::Invalid("Transitions need video clips."));
        }
        let row = |id: &LayerId| {
            rows.get(id)
                .copied()
                .ok_or(Error::Invalid("This clip has no place on the timeline."))
        };
        let own = row(id)?;
        let set = |id: &LayerId, key: &str| {
            self.av_data(id)
                .and_then(|d| d[key].as_str())
                .is_some_and(|v| !v.is_empty() && v != "none")
        };
        // `b` follows `a`: edge to edge, or overlapping under a transition.
        let follows = |a: &LayerId, ra: Row, b: &LayerId, rb: Row| {
            (rb.start - ra.end).abs() < MEETS
                || (rb.start > ra.start && rb.start < ra.end && rb.end > ra.end && (set(a, "vTrOut") || set(b, "vTrIn")))
        };
        let others = || {
            rows.iter()
                .filter(|(other, _)| *other != id && self.layer(other).is_some() && video(other))
        };
        let before = others()
            .find(|(o, r)| follows(o, **r, id, own))
            .map(|(o, _)| (o.clone(), id.clone()));
        let after = others()
            .find(|(o, r)| follows(id, own, o, **r))
            .map(|(o, _)| (id.clone(), o.clone()));
        let pair = if at_end { after.or(before) } else { before.or(after) };
        let black = match name {
            Some("blackin") => Some(false),
            Some("blackout") => Some(true),
            _ => None,
        };
        let write = |id: &LayerId, key: &str, value: Option<String>| {
            Command::Edit(Edit::MediaData {
                id: id.clone(),
                key: key.into(),
                value,
            })
        };
        let clear = |id: &LayerId, side: &str| ["vTr", "vTrDur", "vTrE", "vTrP"].map(|k| write(id, &format!("{k}{side}"), None));
        let range = |id: &LayerId, start: f64, end: f64| {
            Command::Edit(Edit::ClipRange {
                id: id.clone(),
                start,
                end,
                source: source(id),
            })
        };
        let mut all = Vec::new();
        // Take off what is on the cut, and put the cut back in the middle of the overlap.
        let mut unwound = None;
        if let Some((a, b)) = &pair {
            let (ra, rb) = (row(a)?, row(b)?);
            let overlaps = (set(a, "vTrOut") || set(b, "vTrIn")) && rb.start < ra.end - 0.02;
            let cut = if overlaps { (rb.start + ra.end) / 2.0 } else { ra.end };
            unwound = Some((ra, rb, cut, overlaps));
            if set(a, "vTrOut") {
                all.extend(clear(a, "Out"));
            }
            if set(b, "vTrIn") {
                all.extend(clear(b, "In"));
            }
        }
        match (name, black, &pair, unwound) {
            (None, ..) => {
                if let (Some((a, b)), Some((ra, rb, cut, true))) = (&pair, unwound) {
                    all.push(range(a, ra.start, cut));
                    all.push(range(b, cut, rb.end));
                }
                if all.is_empty() {
                    return Ok(None);
                }
            }
            // A black fade belongs to one side of one clip: nothing overlaps.
            (Some(name), Some(out), ..) => {
                let target = match &pair {
                    Some((a, b)) => if out { a } else { b }.clone(),
                    None => id.clone(),
                };
                if let (Some((a, b)), Some((ra, rb, cut, true))) = (&pair, unwound) {
                    all.push(range(a, ra.start, cut));
                    all.push(range(b, cut, rb.end));
                }
                let r = row(&target)?;
                let side = if out { "Out" } else { "In" };
                let length = length.min((r.end - r.start) / 2.0).max(0.1);
                all.push(write(&target, &format!("vTr{side}"), Some(name.into())));
                all.push(write(&target, &format!("vTrDur{side}"), Some(format!("{length:.3}"))));
                all.push(write(&target, &format!("vTrE{side}"), Some("lin".into())));
            }
            (Some(name), None, Some((a, b)), Some((ra, rb, cut, overlaps))) => {
                let (la, lb) = (cut - ra.start, rb.end - if overlaps { cut } else { rb.start });
                let tail = self.spare(a, source(a)).1 + if overlaps { ra.end - cut } else { 0.0 };
                let head = self.spare(b, source(b)).0 + if overlaps { cut - rb.start } else { 0.0 };
                let height = |id: &LayerId| {
                    let z = self.style(id).ok().and_then(|s| s.get("z-index")?.parse::<i64>().ok());
                    (z.unwrap_or(0), self.layers.iter().position(|l| l.id == *id))
                };
                let b_on_top = height(b) > height(a);
                let (top, side, other, top_length) = if b_on_top { (b, "In", "Out", lb) } else { (a, "Out", "In", la) };
                let number = |key: String| self.av_data(top).and_then(|d| d[key.as_str()].as_str()?.parse::<f64>().ok());
                let taken = if set(top, &format!("vTr{other}")) {
                    number(format!("vTrDur{other}")).or_else(|| number("vTrDur".into())).unwrap_or(0.0)
                } else {
                    0.0
                };
                let half = (length / 2.0)
                    .min(tail)
                    .min(head)
                    .min(la - 0.1)
                    .min(lb - 0.1)
                    .min(top_length - taken)
                    .max(0.0);
                let overlap = half >= 0.04;
                let length = if overlap {
                    2.0 * half
                } else {
                    length.min(top_length - taken - 0.05).max(0.1)
                };
                if overlap {
                    // Past its trimmed end a looping clip would start over instead of showing what follows.
                    all.push(write(a, "vLoop", Some("0".into())));
                    all.push(range(a, ra.start, cut + half));
                    all.push(range(b, cut - half, rb.end));
                } else if overlaps {
                    all.push(range(a, ra.start, cut));
                    all.push(range(b, cut, rb.end));
                }
                all.push(write(top, &format!("vTr{side}"), Some(name.into())));
                all.push(write(top, &format!("vTrDur{side}"), Some(format!("{length:.3}"))));
                all.push(write(top, "vTrDur", Some(format!("{length:.3}"))));
            }
            _ => return Err(Error::Invalid("This clip has no neighbour at a cut. Place clips edge to edge.")),
        }
        let command = Command::Batch(all);
        if self.touches_locked(&command) {
            return Err(Error::Invalid("A clip this would change is locked."));
        }
        Ok(Some(command))
    }
}
