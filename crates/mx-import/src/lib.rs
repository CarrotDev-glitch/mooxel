//! Read and write the HTML editor's two file formats without losing anything.
use mx_model::{Format, Key, Layer, LayerId, Project, MIRRORS};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_LAYERS: usize = 500;
const MAX_DEPTH: usize = 5;
type R<T> = Result<T, String>;

fn object(v: Value, what: &str) -> R<Map<String, Value>> {
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(format!("{what} must be an object")),
    }
}

fn array(v: Value, what: &str) -> R<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a),
        _ => Err(format!("{what} must be a list")),
    }
}

/// Take a string field only if it is a string; anything else stays where it is.
fn take_str(m: &mut Map<String, Value>, k: &str) -> Option<String> {
    match m.get(k) {
        Some(Value::String(_)) => m.remove(k).and_then(|v| v.as_str().map(String::from)),
        _ => None,
    }
}

fn number(v: Value) -> R<serde_json::Number> {
    match v {
        Value::Number(n) => Ok(n),
        _ => Err("expected a number".into()),
    }
}

pub fn import(text: &str) -> R<Project> {
    let mut root = object(serde_json::from_str(text).map_err(|e| e.to_string())?, "file")?;
    let mut project = match root.get("schema").and_then(Value::as_str) {
        Some("motionforge.template") => {
            if !root.get("version").and_then(Value::as_f64).is_some_and(|v| v <= 2.0) {
                return Err("unsupported template version".into());
            }
            let mut count = 0;
            let layers = template_layers(array(root.remove("layers").ok_or("no layers")?, "layers")?, 0, &mut count)?;
            let duration = root.remove("duration").map(number).transpose()?;
            Project {
                format: Format::Template,
                duration,
                layers,
                rest: root,
                imported_ids: vec![],
            }
        }
        Some("mooxel.project") => project_v1(root)?,
        _ => return Err("not a Motionforge or Mooxel file".into()),
    };
    project.imported_ids = project.ids();
    let unique: BTreeSet<_> = project.imported_ids.iter().collect();
    if unique.len() != project.imported_ids.len() {
        return Err("duplicate layer id".into());
    }
    Ok(project)
}

fn template_layers(list: Vec<Value>, depth: usize, count: &mut usize) -> R<Vec<Layer>> {
    list.into_iter()
        .map(|v| {
            *count += 1;
            if *count > MAX_LAYERS || depth > MAX_DEPTH {
                return Err("too many layers or nested too deeply".into());
            }
            let mut m = object(v, "layer")?;
            let id = LayerId(format!("L{count}"));
            let keys = match m.remove("keys") {
                None => None,
                Some(k) => Some(
                    object(k, "keys")?
                        .into_iter()
                        .map(|(p, a)| Ok((p, template_keys(a)?)))
                        .collect::<R<BTreeMap<_, _>>>()?,
                ),
            };
            let children = match m.remove("layers") {
                None => None,
                Some(c) => Some(template_layers(array(c, "layers")?, depth + 1, count)?),
            };
            Ok(Layer {
                id,
                kind: take_str(&mut m, "type"),
                name: take_str(&mut m, "name"),
                keys,
                children,
                extra: m,
            })
        })
        .collect()
}

fn template_keys(v: Value) -> R<Vec<Key>> {
    array(v, "key list")?
        .into_iter()
        .map(|k| {
            let a = array(k, "key")?;
            if !(2..=3).contains(&a.len()) {
                return Err("a key has 2 or 3 items".to_string());
            }
            let mut it = a.into_iter();
            let time = number(it.next().unwrap_or_default())?;
            let value = number(it.next().unwrap_or_default())?;
            let ease = match it.next() {
                None => None,
                Some(Value::String(s)) => Some(s),
                Some(_) => return Err("easing must be text".into()),
            };
            Ok(Key {
                time,
                value,
                ease,
                extra: Map::new(),
            })
        })
        .collect()
}

fn project_v1(mut root: Map<String, Value>) -> R<Project> {
    if root.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("unsupported project version".into());
    }
    let mut doc = object(root.remove("doc").ok_or("no doc")?, "doc")?;
    let list = array(doc.remove("layers").ok_or("no layers")?, "layers")?;
    if list.len() > MAX_LAYERS {
        return Err("too many layers".into());
    }
    let mut key_tables = doc.get_mut("state").and_then(|s| s.get_mut("s")).and_then(Value::as_object_mut);
    let mut layers = Vec::new();
    for v in list {
        let mut m = object(v, "layer")?;
        let id = take_str(&mut m, "id").ok_or("layer without id")?;
        let name = m
            .get_mut("data")
            .and_then(Value::as_object_mut)
            .and_then(|d| take_str(d, "layerName"));
        let keys = match key_tables.as_mut().and_then(|t| t.remove(&id)) {
            None => None,
            Some(t) => Some(
                object(t, "key table")?
                    .into_iter()
                    .map(|(p, a)| Ok((p, v1_keys(a)?)))
                    .collect::<R<BTreeMap<_, _>>>()?,
            ),
        };
        layers.push(Layer {
            id: LayerId(id),
            kind: take_str(&mut m, "type"),
            name,
            keys,
            children: None,
            extra: m,
        });
    }
    let duration = doc.remove("duration").map(number).transpose()?;
    root.insert("doc".into(), Value::Object(doc));
    Ok(Project {
        format: Format::Project,
        duration,
        layers,
        rest: root,
        imported_ids: vec![],
    })
}

fn v1_keys(v: Value) -> R<Vec<Key>> {
    array(v, "key list")?
        .into_iter()
        .map(|k| {
            let mut m = object(k, "key")?;
            let time = number(m.remove("time").ok_or("key without time")?)?;
            let value = number(m.remove("value").ok_or("key without value")?)?;
            Ok(Key {
                time,
                value,
                ease: take_str(&mut m, "ease"),
                extra: m,
            })
        })
        .collect()
}

/// Write the project back in the format it came from.
pub fn export(p: &Project) -> R<Value> {
    let mut root = p.rest.clone();
    match p.format {
        Format::Template => {
            if let Some(d) = &p.duration {
                root.insert("duration".into(), Value::Number(d.clone()));
            }
            root.insert("layers".into(), Value::Array(p.layers.iter().map(template_out).collect()));
        }
        Format::Project => {
            let live: BTreeSet<LayerId> = p.ids().into_iter().collect();
            let doc = root.get_mut("doc").and_then(Value::as_object_mut).ok_or("no doc")?;
            let gone: BTreeSet<&str> = p.imported_ids.iter().filter(|i| !live.contains(i)).map(|i| i.0.as_str()).collect();
            if !gone.is_empty() {
                for k in ["state", "p1"] {
                    if let Some(v) = doc.get_mut(k) {
                        prune(v, &gone);
                    }
                }
            }
            if let Some(d) = &p.duration {
                doc.insert("duration".into(), Value::Number(d.clone()));
            }
            let mut layers = Vec::new();
            for l in &p.layers {
                if l.children.is_some() {
                    return Err("mooxel.project v1 cannot hold nested layers".into());
                }
                if let Some(table) = &l.keys {
                    let t: Map<String, Value> = table
                        .iter()
                        .map(|(prop, keys)| (prop.clone(), Value::Array(keys.iter().map(v1_key_out).collect())))
                        .collect();
                    let state = doc.entry("state").or_insert_with(|| json!({}));
                    let s = state
                        .as_object_mut()
                        .ok_or("state must be an object")?
                        .entry("s")
                        .or_insert_with(|| json!({}));
                    s.as_object_mut()
                        .ok_or("state.s must be an object")?
                        .insert(l.id.0.clone(), Value::Object(t));
                }
                // the layer panel keeps its own copy of the name
                if let (Some(name), Some(meta)) = (
                    &l.name,
                    doc.get_mut("state")
                        .and_then(|s| s.pointer_mut(&format!("/t/m/{}", l.id.0)))
                        .and_then(Value::as_object_mut),
                ) {
                    meta.insert("name".into(), Value::String(name.clone()));
                }
                // and `state.g` keeps another, which the editor applies last
                if let (Some(name), Some(data)) = (
                    &l.name,
                    doc.get_mut("state")
                        .and_then(|s| s.pointer_mut(&format!("/g/{}/d", l.id.0)))
                        .and_then(Value::as_object_mut),
                ) {
                    data.insert("layerName".into(), Value::String(name.clone()));
                }
                let mut m = l.extra.clone();
                m.insert("id".into(), Value::String(l.id.0.clone()));
                if let Some(k) = &l.kind {
                    m.insert("type".into(), Value::String(k.clone()));
                }
                if let Some(n) = &l.name {
                    let data = m.entry("data").or_insert_with(|| json!({}));
                    data.as_object_mut()
                        .ok_or("data must be an object")?
                        .insert("layerName".into(), Value::String(n.clone()));
                }
                layers.push(Value::Object(m));
            }
            register_new_layers(doc, p);
            sync_puppet_keys(doc, p);
            doc.insert("layers".into(), Value::Array(layers));
        }
    }
    Ok(Value::Object(root))
}

/// The editor deletes layers missing from `state.v.ids`, and strips effects, blend and so on
/// from layers with no `state.x` entry. Enter layers that were added after import.
fn register_new_layers(doc: &mut Map<String, Value>, p: &Project) {
    let imported: BTreeSet<&LayerId> = p.imported_ids.iter().collect();
    let Some(state) = doc.get_mut("state").and_then(Value::as_object_mut) else {
        return;
    };
    for l in p.layers.iter().filter(|l| !imported.contains(&l.id)) {
        let data = l.extra.get("data");
        let attr = |k: &str| data.and_then(|d| d.get(k)?.as_str()).filter(|s| !s.is_empty());
        if let Some(v) = state.get_mut("v").and_then(Value::as_object_mut) {
            if let Some(ids) = v.get_mut("ids").and_then(Value::as_array_mut) {
                if !ids.iter().any(|i| i.as_str() == Some(&l.id.0)) {
                    ids.push(json!(l.id.0));
                }
            }
            if let Some(d) = v.get_mut("d").and_then(Value::as_object_mut) {
                let media = l.extra.get("media").and_then(|m| m.get("data")?.as_object());
                let settings: Map<String, Value> = media
                    .into_iter()
                    .flatten()
                    .filter(|(k, _)| k.starts_with('v'))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                d.entry(l.id.0.clone())
                    .or_insert_with(|| json!({ "m": settings, "s": attr("segOf"), "op": attr("mfOp"), "r": null }));
            }
        }
        let Some(x) = state.entry("x").or_insert_with(|| json!({})).as_object_mut() else {
            continue;
        };
        for (name, prefix) in MIRRORS {
            let value = if name == "mfBlend" {
                let (mode, keys) = (attr("mfBlend"), attr("mfBlendK"));
                (mode.is_some() || keys.is_some()).then(|| format!("{}|{}", mode.unwrap_or(""), keys.unwrap_or("")))
            } else {
                attr(name).map(String::from)
            };
            if let Some(v) = value {
                x.insert(format!("{prefix}{}", l.id.0), Value::String(v));
            }
        }
    }
}

/// `p1.puppet` keeps its own copy of effect keyframes (`mx:`), applied after `state.s`.
fn sync_puppet_keys(doc: &mut Map<String, Value>, p: &Project) {
    let Some(puppet) = doc.get_mut("p1").and_then(|p1| p1.get_mut("puppet")).and_then(Value::as_object_mut) else {
        return;
    };
    for l in &p.layers {
        let tracks: Map<String, Value> = l
            .keys
            .iter()
            .flatten()
            .filter(|(prop, keys)| prop.starts_with("mx:") && !keys.is_empty())
            .map(|(prop, keys)| (prop.clone(), Value::Array(keys.iter().map(v1_key_out).collect())))
            .collect();
        let Some(all) = puppet.entry("keys").or_insert_with(|| json!({})).as_object_mut() else {
            return;
        };
        if tracks.is_empty() {
            all.remove(&l.id.0);
        } else {
            all.insert(l.id.0.clone(), Value::Object(tracks));
        }
    }
}

/// Remove references to deleted layers: `id`, `prefix:id`, `row-id` and list items.
fn prune(v: &mut Value, gone: &BTreeSet<&str>) {
    let hit = |s: &str| {
        gone.contains(s)
            || s.rsplit_once(':').is_some_and(|(_, id)| gone.contains(id))
            || s.strip_prefix("row-").is_some_and(|id| gone.contains(id))
    };
    match v {
        Value::Object(m) => {
            m.retain(|k, _| !hit(k));
            m.values_mut().for_each(|x| prune(x, gone));
        }
        Value::Array(a) => {
            a.retain(|x| !x.as_str().or_else(|| x.get("id").and_then(Value::as_str)).is_some_and(hit));
            a.iter_mut().for_each(|x| prune(x, gone));
        }
        _ => {}
    }
}

fn template_out(l: &Layer) -> Value {
    let mut m = l.extra.clone();
    if let Some(k) = &l.kind {
        m.insert("type".into(), json!(k));
    }
    if let Some(n) = &l.name {
        m.insert("name".into(), json!(n));
    }
    if let Some(table) = &l.keys {
        let t: Map<String, Value> = table
            .iter()
            .map(|(p, keys)| {
                let list = keys.iter().map(|k| {
                    let mut a = vec![Value::Number(k.time.clone()), Value::Number(k.value.clone())];
                    if let Some(e) = &k.ease {
                        a.push(json!(e));
                    }
                    Value::Array(a)
                });
                (p.clone(), Value::Array(list.collect()))
            })
            .collect();
        m.insert("keys".into(), Value::Object(t));
    }
    if let Some(c) = &l.children {
        m.insert("layers".into(), Value::Array(c.iter().map(template_out).collect()));
    }
    Value::Object(m)
}

fn v1_key_out(k: &Key) -> Value {
    let mut m = k.extra.clone();
    m.insert("time".into(), Value::Number(k.time.clone()));
    m.insert("value".into(), Value::Number(k.value.clone()));
    if let Some(e) = &k.ease {
        m.insert("ease".into(), json!(e));
    }
    Value::Object(m)
}
