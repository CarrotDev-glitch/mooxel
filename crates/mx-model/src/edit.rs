//! Typed edits. Each one becomes a list of small writes that keeps every copy of a value in step,
//! which also makes undo exact.
use crate::timeline::{px, setting};
use crate::view::{camel, BASE_PROPS};
use crate::{clips, css, headers, marks, Command, Effect, Error, Format, Geometry, LayerId, Mask, Project, Row, ThreeD};
use serde::{Deserialize, Serialize};
use serde_json::{json, Number, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    Geometry {
        id: LayerId,
        to: Geometry,
    },
    /// One CSS property. `None` removes it.
    Style {
        id: LayerId,
        property: String,
        value: Option<String>,
    },
    /// Plain text of a text layer. Replaces any rich formatting.
    Text {
        id: LayerId,
        text: String,
    },
    /// Replace the layer effect stack.
    Effects {
        id: LayerId,
        effects: Vec<Effect>,
    },
    Masks {
        id: LayerId,
        masks: Vec<Mask>,
    },
    /// `None` is normal.
    Blend {
        id: LayerId,
        mode: Option<String>,
    },
    /// Replace the definition of a layer that is already 3D.
    ThreeD {
        id: LayerId,
        to: ThreeD,
    },
    /// One `data-v*` setting of a video or audio element. Clip timing is not editable here.
    MediaData {
        id: LayerId,
        key: String,
        value: Option<String>,
    },
    /// Put a clip on the track of `onto`, or on a track of its own.
    MoveToLane {
        id: LayerId,
        onto: Option<LayerId>,
    },
    /// The transition at the start of a clip, or at its end with `out`. `None` removes it.
    Transition {
        id: LayerId,
        out: bool,
        name: Option<String>,
        length: f64,
    },
    /// Trim a clip to a new range on the timeline, keeping its footage in step. `source` is the length of its
    /// file in seconds, where known.
    ClipRange {
        id: LayerId,
        start: f64,
        end: f64,
        source: Option<f64>,
    },
    /// Move a clip in time with its footage, and with its keyframes if `keys`.
    ClipShift {
        id: LayerId,
        by: f64,
        keys: bool,
    },
    /// Show another part of the file, without moving the clip.
    ClipSlip {
        id: LayerId,
        trim_in: f64,
        trim_out: f64,
    },
    /// Cut clips in two at `at`. With no `ids`, every clip under it except the background.
    Split {
        ids: Vec<LayerId>,
        at: f64,
    },
    /// With `ripple`, later clips move up to close the gap.
    Delete {
        ids: Vec<LayerId>,
        ripple: bool,
    },
    /// Copy clips to the end of the selection.
    Duplicate {
        ids: Vec<LayerId>,
    },
    /// Rename the track of a clip.
    Rename {
        id: LayerId,
        name: String,
    },
    Hide {
        id: LayerId,
        hidden: bool,
    },
    Lock {
        id: LayerId,
        locked: bool,
    },
    /// Move a track one place up or down.
    Reorder {
        id: LayerId,
        up: bool,
    },
    /// Add or take away the marker on this frame.
    Marker {
        at: f64,
    },
    InOut {
        mark_in: Option<f64>,
        mark_out: Option<f64>,
    },
    /// Move several clips together.
    MoveClips {
        ids: Vec<LayerId>,
        by: f64,
    },
    /// Move the keyframes on one frame, or delete them.
    Keys {
        id: LayerId,
        from: f64,
        to: Option<f64>,
    },
}

/// Settings the editor applies from `state.x`, by attribute, with the key prefix used there.
pub const MIRRORS: [(&str, &str); 12] = [
    ("mfx", ""),
    ("mfMasks", "mm:"),
    ("mfMpath", "mp:"),
    ("mfMatte", "mt:"),
    ("mfBlend", "bm:"),
    ("mfRig", "rg:"),
    ("mfwarp", "w:"),
    ("mfLabel", "lbl:"),
    ("c3", "c3:"),
    ("m3d", "m3d:"),
    ("m3cam", "m3c:"),
    ("m3light", "m3l:"),
];

/// Template style properties the editor's loader keeps.
const TEMPLATE_STYLE: [&str; 19] = [
    "font-weight",
    "font-style",
    "letter-spacing",
    "line-height",
    "text-align",
    "text-transform",
    "color",
    "text-shadow",
    "background",
    "background-size",
    "background-position",
    "background-repeat",
    "border",
    "border-radius",
    "box-shadow",
    "filter",
    "opacity",
    "pointer-events",
    "mix-blend-mode",
];

fn path(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

pub(crate) fn set_path(parts: &[&str], value: Option<Value>) -> Command {
    Command::SetPath { path: path(parts), value }
}

fn field(id: &LayerId, name: &str, value: Option<Value>) -> Command {
    Command::SetField {
        id: id.clone(),
        field: name.into(),
        value,
    }
}

/// A copy of an object-valued layer field with one member changed.
fn member(p: &Project, id: &LayerId, name: &str, key: &str, value: Option<Value>) -> Result<Command, Error> {
    let mut map = match p.require(id)?.extra.get(name) {
        None => Default::default(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err(Error::Invalid("field is not an object")),
    };
    match value {
        Some(v) => drop(map.insert(key.into(), v)),
        None => drop(map.remove(key)),
    }
    Ok(field(id, name, Some(Value::Object(map))))
}

fn text_of<T: Serialize>(v: &T) -> Result<String, Error> {
    serde_json::to_string(v).map_err(|_| Error::Invalid("value cannot be written"))
}

/// Write a `data-*` attribute to the layer, `state.g`, `state.x` and, for effects, `p1.puppet`.
fn data_writes(p: &Project, id: &LayerId, attr: &str, value: Option<String>) -> Result<Vec<Command>, Error> {
    let v = value.clone().map(Value::String);
    let mut out = vec![member(p, id, "data", attr, v.clone())?];
    let skipped = attr.starts_with("mfx") || attr == "mfMpath";
    if !skipped && p.state("g", id).and_then(|g| g.get("d")).is_some() {
        out.push(set_path(&["doc", "state", "g", &id.0, "d", attr], v.clone()));
    }
    let has_state = p.rest.get("doc").and_then(|d| d.get("state")).is_some();
    if let Some((_, prefix)) = MIRRORS.iter().find(|m| m.0 == attr).filter(|_| has_state) {
        let key = format!("{prefix}{}", id.0);
        let mirrored = if attr == "mfBlend" {
            let keys = p.data_attr(id, "mfBlendK")?.unwrap_or_default();
            (value.is_some() || !keys.is_empty()).then(|| json!(format!("{}|{keys}", value.clone().unwrap_or_default())))
        } else {
            v.clone()
        };
        out.push(set_path(&["doc", "state", "x", &key], mirrored));
    }
    let puppet = p.rest.get("doc").and_then(|d| d.get("p1")?.get("puppet"));
    if attr == "mfx" && puppet.is_some() {
        out.push(set_path(&["doc", "p1", "puppet", "stacks", &id.0], v));
    }
    Ok(out)
}

fn style_writes(p: &Project, id: &LayerId, property: &str, value: Option<&str>) -> Result<Vec<Command>, Error> {
    if value.is_some_and(|v| !css::check(property, v)) {
        return Err(Error::Invalid("style value"));
    }
    if p.format == Format::Template {
        if value.is_some_and(|v| !TEMPLATE_STYLE.contains(&property) || v.len() > 300) {
            return Err(Error::Invalid("the template loader would drop this style"));
        }
        return Ok(vec![member(p, id, "style", &camel(property), value.map(|v| json!(v)))?]);
    }
    style_copies(p, id, property, value)
}

/// The same property in `css` and in whichever of `state.b` or `state.g` the editor applies over it.
fn style_copies(p: &Project, id: &LayerId, property: &str, value: Option<&str>) -> Result<Vec<Command>, Error> {
    let inline = p.require(id)?.extra.get("css").and_then(Value::as_str).unwrap_or("");
    let mut out = vec![field(id, "css", Some(json!(css::set(inline, property, value))))];
    if BASE_PROPS.contains(&property) {
        if p.state("b", id).is_some() {
            out.push(set_path(&["doc", "state", "b", &id.0, property], Some(json!(value.unwrap_or("")))));
        }
    } else if let Some(c) = p.state("g", id).and_then(|g| g.get("c")).and_then(Value::as_str) {
        out.push(set_path(
            &["doc", "state", "g", &id.0, "c"],
            Some(json!(css::set(c, property, value))),
        ));
    }
    Ok(out)
}

const MASK_PROPS: [&str; 7] = [
    "mask",
    "-webkit-mask",
    "mask-image",
    "-webkit-mask-image",
    "-webkit-mask-size",
    "-webkit-mask-position",
    "-webkit-mask-repeat",
];

/// Apply one style change now, so that the next one sees it. Values come from the editor, so are not checked.
fn rewrite_style(p: &mut Project, id: &LayerId, property: &str, value: Option<&str>) -> Result<Command, Error> {
    Command::Batch(style_copies(p, id, property, value)?).apply(p)
}

/// The editor paints effects and masks onto a layer and then applies `state.g` over the result, hiding
/// any change. Fold that entry into the layer and drop it, before editing a layer with painted output.
fn fold_generic(p: &mut Project, id: &LayerId) -> Result<Command, Error> {
    let layer = p.require(id)?;
    let Some(generic) = p.state("g", id).cloned() else {
        return Ok(Command::Batch(Vec::new()));
    };
    let mut out = Vec::new();
    if let Some(c) = generic.get("c").and_then(Value::as_str) {
        let mut css = layer.extra.get("css").and_then(Value::as_str).unwrap_or("").to_string();
        for (name, _) in css::declarations(&css.clone()) {
            if !BASE_PROPS.contains(&name.as_str()) {
                css = css::set(&css, &name, None);
            }
        }
        let rest: Vec<String> = css::declarations(c).iter().map(|(n, v)| format!("{n}: {v};")).collect();
        out.push(field(id, "css", Some(json!(format!("{css} {}", rest.join(" ")).trim()))));
    }
    if let Some(Value::Object(d)) = generic.get("d") {
        let mut data = layer.extra.get("data").and_then(Value::as_object).cloned().unwrap_or_default();
        // what the editor leaves out of `state.g` stays; the rest is what `state.g` says
        data.retain(|k, _| k.starts_with("mfx") || matches!(k.as_str(), "segOf" | "mfOp" | "mfPath" | "mfPop" | "mfOpen" | "mfMpath"));
        data.extend(d.iter().filter(|(k, _)| *k != "layerName").map(|(k, v)| (k.clone(), v.clone())));
        out.push(field(id, "data", Some(Value::Object(data))));
    }
    if let Some(h) = generic.get("h") {
        out.push(field(id, "html", Some(h.clone())));
    }
    out.push(set_path(&["doc", "state", "g", &id.0], None));
    Command::Batch(out).apply(p)
}

/// Remove the empty `<i class="mfx-ov">` elements some effects add inside a layer.
fn without_overlays(markup: &str) -> String {
    let mut out = markup.to_string();
    while let Some(a) = out.find("<i class=\"mfx-ov\"") {
        let Some(len) = out[a..].find("</i>") else { break };
        out.replace_range(a..a + len + 4, "");
    }
    out
}

fn strip_overlays(p: &Project, id: &LayerId) -> Result<Vec<Command>, Error> {
    let mut out = Vec::new();
    if let Some(h) = p.require(id)?.extra.get("html").and_then(Value::as_str) {
        out.push(field(id, "html", Some(json!(without_overlays(h)))));
    }
    if let Some(h) = p.state("g", id).and_then(|g| g.get("h")).and_then(Value::as_str) {
        out.push(set_path(&["doc", "state", "g", &id.0, "h"], Some(json!(without_overlays(h)))));
    }
    Ok(out)
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

fn inside(n: &Number, low: f64, high: f64) -> bool {
    n.as_f64().is_some_and(|v| v > low && v < high)
}

impl Edit {
    pub(crate) fn apply(&self, p: &mut Project) -> Result<Command, Error> {
        let mut undo = Vec::new();
        let done = self.steps(p, &mut undo).and_then(|w| Command::Batch(w).apply(p));
        match done {
            Ok(u) => {
                undo.push(u);
                undo.reverse();
                Ok(Command::Batch(undo))
            }
            Err(e) => {
                Command::roll_back(p, undo);
                Err(e)
            }
        }
    }

    /// The writes still to make. Steps already made are recorded in `undo`.
    fn steps(&self, p: &mut Project, undo: &mut Vec<Command>) -> Result<Vec<Command>, Error> {
        let template = p.format == Format::Template;
        if let Edit::Geometry { id, .. } | Edit::Style { id, .. } = self {
            if !template && (!p.effects(id)?.is_empty() || !p.masks(id)?.is_empty()) {
                undo.push(fold_generic(p, id)?);
            }
        }
        if let Edit::Style { id, property, .. } = self {
            let painted = (property == "filter" && !p.effects(id)?.is_empty()) || (property.contains("mask") && !p.masks(id)?.is_empty());
            if !template && painted {
                return Err(Error::Invalid("this property is painted from the effect or mask list"));
            }
        }
        Ok(match self {
            Edit::Geometry { id, to } => match (to, p.format) {
                (Geometry::Relative { x, y, w, h }, Format::Template) => {
                    if ![Some(x), Some(y), Some(w), h.as_ref()]
                        .into_iter()
                        .flatten()
                        .all(|n| inside(n, -3.0, 4.0))
                    {
                        return Err(Error::Invalid("box values must be between -3 and 4"));
                    }
                    let mut b = serde_json::Map::new();
                    if let Some(Value::Object(old)) = p.require(id)?.extra.get("box") {
                        b = old.clone();
                    }
                    b.insert("x".into(), Value::Number(x.clone()));
                    b.insert("y".into(), Value::Number(y.clone()));
                    b.insert("w".into(), Value::Number(w.clone()));
                    match h {
                        Some(h) => drop(b.insert("h".into(), Value::Number(h.clone()))),
                        None => drop(b.remove("h")),
                    }
                    vec![field(id, "box", Some(Value::Object(b)))]
                }
                (
                    Geometry::Css {
                        left,
                        top,
                        width,
                        height,
                        transform,
                        opacity,
                        translate,
                    },
                    Format::Project,
                ) => {
                    let list: Vec<_> = BASE_PROPS
                        .into_iter()
                        .zip([left, top, width, height, transform, opacity, translate])
                        .map(|(k, v)| (k, (!v.is_empty()).then(|| v.clone())))
                        .collect();
                    for (property, value) in list {
                        undo.push(rewrite_style(p, id, property, value.as_deref())?);
                    }
                    Vec::new()
                }
                _ => return Err(Error::Invalid("geometry units do not match the file format")),
            },
            Edit::Style { id, property, value } => style_writes(p, id, property, value.as_deref())?,
            Edit::Text { id, text } => {
                let layer = p.require(id)?;
                if layer.kind.as_deref() != Some("text") {
                    return Err(Error::Invalid("not a text layer"));
                }
                if template {
                    vec![field(id, "text", Some(json!(text)))]
                } else {
                    let markup = json!(html(text));
                    let mut out = vec![field(id, "html", Some(markup.clone()))];
                    if p.state("g", id).and_then(|g| g.get("h")).is_some() {
                        out.push(set_path(&["doc", "state", "g", &id.0, "h"], Some(markup)));
                    }
                    out
                }
            }
            Edit::Effects { id, effects } => {
                if p.effects(id)? == *effects {
                    return Ok(Vec::new());
                }
                if effects.len() > 8 {
                    return Err(Error::Invalid("at most 8 effects"));
                }
                let list = (!effects.is_empty()).then_some(effects);
                if template {
                    let v = list.map(serde_json::to_value).transpose().map_err(|_| Error::Invalid("effects"))?;
                    p.require(id)?;
                    vec![field(id, "fx", v)]
                } else {
                    undo.push(fold_generic(p, id)?);
                    // the saved filter includes what the old stack painted
                    if !p.effects(id)?.is_empty() {
                        let base = p.data_attr(id, "mfxBase")?.filter(|b| !b.is_empty());
                        undo.push(rewrite_style(p, id, "filter", base.as_deref())?);
                        undo.push(Command::Batch(strip_overlays(p, id)?).apply(p)?);
                    }
                    let mut out = data_writes(p, id, "mfx", list.map(text_of).transpose()?)?;
                    // `data` was just rewritten, so the second attribute starts from that copy
                    let mut data = match &out[0] {
                        Command::SetField {
                            value: Some(Value::Object(m)),
                            ..
                        } => m.clone(),
                        _ => Default::default(),
                    };
                    match list {
                        Some(_) => drop(data.insert("mfxOn".into(), json!("1"))),
                        None => drop(data.remove("mfxOn")),
                    }
                    out[0] = field(id, "data", Some(Value::Object(data)));
                    out
                }
            }
            Edit::Masks { id, masks } => {
                if p.masks(id)? == *masks {
                    return Ok(Vec::new());
                }
                let list = (!masks.is_empty()).then_some(masks);
                if template {
                    let v = list.map(serde_json::to_value).transpose().map_err(|_| Error::Invalid("masks"))?;
                    p.require(id)?;
                    vec![field(id, "masks", v)]
                } else {
                    undo.push(fold_generic(p, id)?);
                    // likewise `mask-image` is painted from the mask list
                    if !p.masks(id)?.is_empty() {
                        for property in MASK_PROPS {
                            undo.push(rewrite_style(p, id, property, None)?);
                        }
                    }
                    data_writes(p, id, "mfMasks", list.map(text_of).transpose()?)?
                }
            }
            Edit::Blend { id, mode } => {
                let mode = mode.clone().filter(|m| m != "normal");
                if mode
                    .as_ref()
                    .is_some_and(|m| m.is_empty() || !m.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                {
                    return Err(Error::Invalid("blend mode"));
                }
                if template {
                    let old = p.require(id)?.extra.get("blend").and_then(Value::as_object).cloned();
                    let mut blend = old.unwrap_or_default();
                    let has_keys = blend.get("k").and_then(Value::as_array).is_some_and(|k| !k.is_empty());
                    blend.insert("m".into(), json!(mode.as_deref().unwrap_or("normal")));
                    let keep = mode.is_some() || has_keys;
                    vec![field(id, "blend", keep.then_some(Value::Object(blend)))]
                } else {
                    data_writes(p, id, "mfBlend", mode)?
                }
            }
            Edit::ThreeD { id, to } => {
                if p.three_d(id)?.is_none() {
                    return Err(Error::Invalid("not a 3D layer"));
                }
                if template {
                    vec![field(id, "m3", Some(serde_json::to_value(to).map_err(|_| Error::Invalid("3D"))?))]
                } else {
                    let attr = p.three_d_attr(id)?.ok_or(Error::Invalid("not a 3D layer"))?;
                    data_writes(p, id, attr, Some(text_of(to)?))?
                }
            }
            Edit::MediaData { id, key, value } => media_writes(p, id, key, value.clone())?,
            Edit::MoveToLane { id, onto } => {
                crate::clips::move_to_lane(p, undo, id, onto.as_ref())?;
                Vec::new()
            }
            Edit::Transition { id, out, name, length } => {
                if headers::panel_flag(p, &id.0, "locked", true) {
                    return Err(Error::Invalid("The clip is locked."));
                }
                let (kind, duration) = if *out { ("vTrOut", "vTrDurOut") } else { ("vTrIn", "vTrDurIn") };
                let length = name.as_ref().map(|_| format!("{length:.2}"));
                media_data(p, id, &[(kind, name.clone()), (duration, length)])?
            }
            Edit::ClipRange { id, start, end, source } => clip_range(p, id, Row { start: *start, end: *end }, *source)?,
            Edit::ClipShift { id, by, keys } => clip_shift(p, id, *by, *keys)?,
            Edit::ClipSlip { id, trim_in, trim_out } => clip_slip(p, id, *trim_in, *trim_out)?,
            Edit::Split { ids, at } => {
                clips::split(p, undo, ids, *at)?;
                Vec::new()
            }
            Edit::Delete { ids, ripple } => {
                clips::delete(p, undo, ids, *ripple)?;
                Vec::new()
            }
            Edit::Duplicate { ids } => {
                clips::duplicate(p, undo, ids)?;
                Vec::new()
            }
            Edit::Marker { at } => marks::marker(p, *at)?,
            Edit::InOut { mark_in, mark_out } => marks::in_out(p, *mark_in, *mark_out)?,
            Edit::MoveClips { ids, by } => {
                marks::shift(p, undo, ids, *by)?;
                Vec::new()
            }
            Edit::Keys { id, from, to } => marks::keys(p, id, *from, *to)?,
            Edit::Rename { id, name } => {
                headers::rename(p, undo, id, name)?;
                Vec::new()
            }
            Edit::Hide { id, hidden } => {
                headers::hide(p, undo, id, *hidden)?;
                Vec::new()
            }
            Edit::Lock { id, locked } => {
                headers::lock(p, undo, id, *locked)?;
                Vec::new()
            }
            Edit::Reorder { id, up } => {
                headers::reorder(p, undo, id, *up)?;
                Vec::new()
            }
        })
    }
}

fn media_writes(p: &Project, id: &LayerId, key: &str, value: Option<String>) -> Result<Vec<Command>, Error> {
    let is_setting =
        key.len() > 1 && key.starts_with('v') && key.as_bytes()[1].is_ascii_uppercase() && key.bytes().all(|b| b.is_ascii_alphanumeric());
    if !is_setting {
        return Err(Error::Invalid("not a media setting"));
    }
    if matches!(key, "vIn" | "vOut" | "vAnchor") {
        return Err(Error::Invalid("clip timing is changed by trimming the clip"));
    }
    let module: Option<(&str, &str)> = match key {
        "vGrade" => Some(("color", "grades")),
        "vGradeVers" => Some(("colorVers", "")),
        "vFx" => Some(("fx", "stacks")),
        "vAud" => Some(("audio", "clips")),
        "vTrk" => Some(("mtrk", "")),
        _ => None,
    };
    let parsed: Option<Value> = match (&value, key) {
        (Some(s), "vGrade" | "vFx" | "vTrk") => Some(serde_json::from_str(s).map_err(|_| Error::Invalid("setting must be JSON"))?),
        (s, _) => s.clone().map(Value::String),
    };
    let mut out = media_data(p, id, &[(key, value)])?;
    if let Some((name, table)) = module {
        if p.rest.get("doc").and_then(|d| d.get("p1")?.get(name)).is_some() {
            let parts: Vec<&str> = ["doc", "p1", name, table, &id.0].into_iter().filter(|s| !s.is_empty()).collect();
            out.push(set_path(&parts, parsed));
        }
    }
    Ok(out)
}

/// Settings in the `data` of a media layer, and in the copy under `state.v` where there is one.
pub(crate) fn media_data(p: &Project, id: &LayerId, set: &[(&str, Option<String>)]) -> Result<Vec<Command>, Error> {
    let Some(Value::Object(mut media)) = p.require(id)?.extra.get("media").cloned() else {
        return Err(Error::Invalid("not a media layer"));
    };
    let data = media.entry("data").or_insert_with(|| json!({}));
    let data = data.as_object_mut().ok_or(Error::Invalid("media data"))?;
    for (key, value) in set {
        match value {
            Some(v) => drop(data.insert(key.to_string(), json!(v))),
            None => drop(data.remove(*key)),
        }
    }
    let mut out = vec![field(id, "media", Some(Value::Object(media)))];
    let copied = p
        .rest
        .get("doc")
        .and_then(|d| d.get("state")?.get("v")?.get("d")?.get(&id.0)?.get("m"))
        .is_some();
    if copied {
        for (key, value) in set {
            out.push(set_path(
                &["doc", "state", "v", "d", &id.0, "m", key],
                value.clone().map(Value::String),
            ));
        }
    }
    Ok(out)
}

/// A setting as the editor keeps it, without the noise of the arithmetic.
pub(crate) fn text(v: f64) -> String {
    ((v * 1e6).round() / 1e6).to_string()
}

/// Write one row of `state.c`, in the units of `row-bg`.
pub(crate) fn row_write(p: &Project, id: &LayerId, to: Row) -> Result<Command, Error> {
    const NO_ROW: Error = Error::Invalid("the layer has no timeline row");
    let mut rows = p.rest.get("doc").and_then(|d| d["state"]["c"].as_array()).ok_or(NO_ROW)?.clone();
    let full = rows
        .iter()
        .find(|r| r["id"] == "row-bg")
        .and_then(|r| px(&r["width"]))
        .ok_or(NO_ROW)?;
    let name = format!("row-{}", id.0);
    let row = rows
        .iter_mut()
        .find(|r| r["id"] == name.as_str())
        .and_then(Value::as_object_mut)
        .ok_or(NO_ROW)?;
    let scale = full / p.length();
    row.insert("left".into(), json!(format!("{}px", text(to.start * scale))));
    row.insert("width".into(), json!(format!("{}px", text((to.end - to.start) * scale))));
    let mut out = vec![set_path(&["doc", "state", "c"], Some(Value::Array(rows)))];
    // The editor sets the rows from its `state.v` ranges when it opens a file.
    if p.state("v", &LayerId("d".into())).and_then(|d| d.get(&id.0)).is_some() {
        let seconds = |v: f64| time(v).map(Value::Number);
        let range = Value::Array(vec![seconds(to.start)?, seconds(to.end)?]);
        out.push(set_path(&["doc", "state", "v", "d", &id.0, "r"], Some(range)));
    }
    Ok(Command::Batch(out))
}

/// The editor's `videoAfterTrim`.
fn clip_range(p: &Project, id: &LayerId, to: Row, source: Option<f64>) -> Result<Vec<Command>, Error> {
    let was = *p.rows().get(id).ok_or(Error::Invalid("the layer has no timeline row"))?;
    // A row that already runs past the end may stay there.
    if !(to.start >= 0.0 && to.end > to.start && to.end <= p.length().max(was.end) + 1e-6) {
        return Err(Error::Invalid("the clip must lie inside the timeline"));
    }
    let mut out = vec![row_write(p, id, to)?];
    // A frozen clip holds the frame at `vIn`, wherever its edges are.
    let Some(data) = p.av_data(id).filter(|d| d["vFreeze"] != "1") else {
        return Ok(out);
    };
    let anchor = setting(data, "vAnchor").unwrap_or(was.start);
    let speed = setting(data, "vSpeed").filter(|s| *s != 0.0).unwrap_or(1.0);
    let source = source.filter(|d| d.is_finite() && *d > 0.0);
    let (start_moved, end_moved) = ((to.start - was.start).abs() > 1e-4, (to.end - was.end).abs() > 1e-4);
    let mut trim_in = setting(data, "vIn").unwrap_or(0.0);
    let mut set = vec![("vAnchor", Some(text(if start_moved { to.start } else { anchor })))];
    if start_moved {
        trim_in = (trim_in + (to.start - anchor) * speed).max(0.0);
        if let Some(d) = source {
            trim_in = trim_in.min((d - 0.05).max(0.0));
        }
        set.push(("vIn", Some(text(trim_in))));
    }
    if start_moved || end_moved {
        let mut trim_out = setting(data, "vOut").filter(|b| *b > trim_in).or(source).unwrap_or(trim_in + 1.0);
        if end_moved {
            trim_out = trim_in + (to.end - to.start) * speed;
        }
        if let Some(d) = source {
            trim_out = trim_out.min(d);
        }
        set.push(("vOut", Some(text(trim_out.max(trim_in + 0.05)))));
    }
    out.extend(media_data(p, id, &set)?);
    Ok(out)
}

pub(crate) fn time(seconds: f64) -> Result<Number, Error> {
    let t = (seconds.max(0.0) * 1e6).round() / 1e6;
    // whole seconds are written without a decimal point, as the editor writes them
    if t.fract() == 0.0 {
        Ok(Number::from(t as u64))
    } else {
        Number::from_f64(t).ok_or(Error::Invalid("time"))
    }
}

/// The editor's `rippleShift`, for one clip.
pub(crate) fn clip_shift(p: &Project, id: &LayerId, by: f64, with_keys: bool) -> Result<Vec<Command>, Error> {
    let was = *p.rows().get(id).ok_or(Error::Invalid("the layer has no timeline row"))?;
    if !(by.is_finite() && was.start + by >= -1e-3) {
        return Err(Error::Invalid("a clip cannot start before the timeline"));
    }
    let to = Row {
        start: (was.start + by).max(0.0),
        end: was.end + by,
    };
    let mut out = vec![row_write(p, id, to)?];
    if let Some(data) = p.av_data(id) {
        let anchor = setting(data, "vAnchor").unwrap_or(was.start);
        out.extend(media_data(p, id, &[("vAnchor", Some(text(anchor + by)))])?);
    }
    for (prop, keys) in p.require(id)?.keys.iter().flatten().filter(|_| with_keys) {
        let mut keys = keys.clone();
        for key in &mut keys {
            key.time = time(key.time.as_f64().ok_or(Error::Invalid("key time"))? + by)?;
        }
        out.push(Command::SetKeys {
            id: id.clone(),
            prop: prop.clone(),
            keys: Some(keys),
        });
    }
    Ok(out)
}

/// The editor's `slip`.
fn clip_slip(p: &Project, id: &LayerId, trim_in: f64, trim_out: f64) -> Result<Vec<Command>, Error> {
    let was = *p.rows().get(id).ok_or(Error::Invalid("the layer has no timeline row"))?;
    let data = p.av_data(id).ok_or(Error::Invalid("only video and sound can be slipped"))?;
    if !(trim_in >= 0.0 && trim_out > trim_in) {
        return Err(Error::Invalid("the footage range is empty"));
    }
    let anchor = setting(data, "vAnchor").unwrap_or(was.start);
    let set = [
        ("vAnchor", Some(text(anchor))),
        ("vIn", Some(text(trim_in))),
        ("vOut", Some(text(trim_out))),
    ];
    media_data(p, id, &set)
}
