//! Typed edits. Each one becomes a list of small writes that keeps every copy of a value in step,
//! which also makes undo exact.
use crate::view::{camel, BASE_PROPS};
use crate::{css, Command, Effect, Error, Format, Geometry, LayerId, Mask, Project, ThreeD};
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

fn set_path(parts: &[&str], value: Option<Value>) -> Command {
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
        return Err(Error::Invalid("clip timing also lives in the timeline and is not editable yet"));
    }
    let Some(Value::Object(mut media)) = p.require(id)?.extra.get("media").cloned() else {
        return Err(Error::Invalid("not a media layer"));
    };
    // `p1` holds parsed copies of these; its restore runs last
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
    let data = media.entry("data").or_insert_with(|| json!({}));
    let data = data.as_object_mut().ok_or(Error::Invalid("media data"))?;
    match &value {
        Some(v) => drop(data.insert(key.into(), json!(v))),
        None => drop(data.remove(key)),
    }
    let mut out = vec![field(id, "media", Some(Value::Object(media)))];
    if p.rest
        .get("doc")
        .and_then(|d| d.get("state")?.get("v")?.get("d")?.get(&id.0)?.get("m"))
        .is_some()
    {
        out.push(set_path(&["doc", "state", "v", "d", &id.0, "m", key], value.map(Value::String)));
    }
    if let Some((name, table)) = module {
        if p.rest.get("doc").and_then(|d| d.get("p1")?.get(name)).is_some() {
            let parts: Vec<&str> = ["doc", "p1", name, table, &id.0].into_iter().filter(|s| !s.is_empty()).collect();
            out.push(set_path(&parts, parsed));
        }
    }
    Ok(out)
}
