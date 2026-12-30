//! Layer headers: rename, hide, lock and reorder. Each acts on every clip of a track.
//! Follows the HTML editor's layer panel, which keeps its own tree in `state.t`.
use crate::edit::set_path;
use crate::{Command, Error, Format, Layer, LayerId, Project};
use serde_json::{json, Map, Value};

fn run(p: &mut Project, undo: &mut Vec<Command>, command: Command) -> Result<(), Error> {
    undo.push(command.apply(p)?);
    Ok(())
}

fn tree<'a>(p: &'a Project, part: &str) -> Option<&'a Value> {
    p.state("t", &LayerId(part.into()))
}

/// Whether the layer panel has `flag` set to `value` on the layer or a group around it.
pub(crate) fn panel_flag(p: &Project, id: &str, flag: &str, value: bool) -> bool {
    // An audio track is locked as a whole: by the lock on the clip its other clips were split from.
    if flag == "locked" && value {
        let layer = p.layer(&LayerId(id.into()));
        if layer.and_then(|l| l.extra.get("media")).is_some_and(|m| m["kind"] == "audio") {
            let root = p.track(&LayerId(id.into()));
            if root != id && own_flag(p, &root, flag, value) {
                return true;
            }
        }
    }
    own_flag(p, id, flag, value)
}

/// The flag on a layer or on a group it is in.
fn own_flag(p: &Project, id: &str, flag: &str, value: bool) -> bool {
    let (mut at, mut depth) = (id, 0);
    while depth < 64 {
        if tree(p, "m").and_then(|m| m.get(at)?.get(flag)?.as_bool()) == Some(value) {
            return true;
        }
        match tree(p, "p").and_then(|up| up.get(at)?.as_str()) {
            Some(parent) if parent != "root" => at = parent,
            _ => break,
        }
        depth += 1;
    }
    false
}

/// The clips that share the track of `id`.
fn members(p: &Project, id: &LayerId) -> Result<Vec<LayerId>, Error> {
    if p.format != Format::Project {
        return Err(Error::Invalid("templates have no layer panel"));
    }
    p.require(id)?;
    let track = p.track(id);
    Ok(p.layers.iter().filter(|l| p.track(&l.id) == track).map(|l| l.id.clone()).collect())
}

/// Give every layer its place in `state.t`, as the editor does on opening.
fn ensure(p: &mut Project, undo: &mut Vec<Command>) -> Result<(), Error> {
    let missing: Vec<Layer> = p
        .layers
        .iter()
        .filter(|l| tree(p, "m").and_then(|m| m.get(&l.id.0)).is_none())
        .cloned()
        .collect();
    for l in missing {
        let id = l.id.0.as_str();
        let entry = json!({"id": id, "kind": "layer", "type": l.kind.as_deref().unwrap_or("rectangle"),
            "visible": true, "locked": false, "renamed": false, "name": l.name.as_deref().unwrap_or(id)});
        let mut root = tree(p, "k").and_then(|k| k.get("root")?.as_array()).cloned().unwrap_or_default();
        if !root.iter().any(|v| v == id) {
            root.insert(0, json!(id));
        }
        for (part, key, value) in [
            ("m", id, entry),
            ("p", id, json!("root")),
            ("k", id, json!([])),
            ("k", "root", Value::Array(root)),
        ] {
            run(p, undo, set_path(&["doc", "state", "t", part, key], Some(value)))?;
        }
    }
    Ok(())
}

pub(crate) fn rename(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, name: &str) -> Result<(), Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(Error::Invalid("Type a name for the layer."));
    }
    let ids = members(p, id)?;
    ensure(p, undo)?;
    for id in ids {
        // Export copies the name to `data` and `state.g`.
        run(
            p,
            undo,
            Command::SetName {
                id: id.clone(),
                name: Some(name.into()),
            },
        )?;
        run(p, undo, set_path(&["doc", "state", "t", "m", &id.0, "name"], Some(json!(name))))?;
        run(p, undo, set_path(&["doc", "state", "t", "m", &id.0, "renamed"], Some(json!(true))))?;
    }
    Ok(())
}

/// Set `visible` or `locked` in the panel, and the class and `cls` the editor saves with the layer.
fn switch(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, flag: &str, on: bool) -> Result<(), Error> {
    let ids = members(p, id)?;
    ensure(p, undo)?;
    let lock = flag == "locked";
    let (class, value, effective) = if lock { ("mf-locked", on, true) } else { ("mf-hidden", !on, false) };
    for id in ids {
        run(p, undo, set_path(&["doc", "state", "t", "m", &id.0, flag], Some(json!(value))))?;
        let classed = panel_flag(p, &id.0, flag, effective);
        let extra = &p.require(&id)?.extra;
        let (classes, cls) = (extra.get("classes").and_then(Value::as_array).cloned(), extra.contains_key("cls"));
        if let Some(mut classes) = classes {
            classes.retain(|c| c != class);
            if classed {
                classes.push(json!(class));
            }
            let value = Some(Value::Array(classes));
            run(
                p,
                undo,
                Command::SetField {
                    id: id.clone(),
                    field: "classes".into(),
                    value,
                },
            )?;
        }
        if lock && (cls || classed) {
            let value = Some(Value::Bool(classed));
            run(
                p,
                undo,
                Command::SetField {
                    id: id.clone(),
                    field: "cls".into(),
                    value,
                },
            )?;
        }
    }
    Ok(())
}

pub(crate) fn hide(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, hidden: bool) -> Result<(), Error> {
    switch(p, undo, id, "visible", hidden)
}

pub(crate) fn lock(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, locked: bool) -> Result<(), Error> {
    switch(p, undo, id, "locked", locked)
}

/// Layer ids from the top down, as the panel's tree lists them.
fn flatten(p: &Project, lists: &Map<String, Value>, key: &str, out: &mut Vec<LayerId>, depth: usize) {
    for id in lists
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let layer = LayerId(id.into());
        if p.layer(&layer).is_some() && !out.contains(&layer) {
            out.push(layer);
        }
        if depth < 64 {
            flatten(p, lists, id, out, depth + 1);
        }
    }
}

/// Move the track one place up or down among its neighbours, in `state.t.k` and in the layer array.
pub(crate) fn reorder(p: &mut Project, undo: &mut Vec<Command>, id: &LayerId, up: bool) -> Result<(), Error> {
    members(p, id)?;
    ensure(p, undo)?;
    let parent = tree(p, "p").and_then(|m| m.get(&id.0)?.as_str()).unwrap_or("root").to_string();
    let list = tree(p, "k").and_then(|k| k.get(&parent)?.as_array()).cloned().unwrap_or_default();
    // Clips of one track move as one; anything else, such as a group, by itself.
    let unit = |v: &Value| v.as_str().map(|s| p.track(&LayerId(s.into()))).unwrap_or_default();
    let mut units: Vec<(String, Vec<Value>)> = Vec::new();
    for v in list {
        let key = unit(&v);
        match units.iter_mut().find(|u| u.0 == key) {
            Some(u) => u.1.push(v),
            None => units.push((key, vec![v])),
        }
    }
    let track = p.track(id);
    let at = units
        .iter()
        .position(|u| u.0 == track)
        .ok_or(Error::Invalid("the layer is not in the panel"))?;
    let to = if up {
        at.checked_sub(1)
    } else {
        Some(at + 1).filter(|i| *i < units.len())
    };
    let to = to.ok_or(Error::Invalid(if up {
        "The layer is already at the top."
    } else {
        "The layer is already at the bottom."
    }))?;
    units.swap(at, to);
    let list: Vec<Value> = units.into_iter().flat_map(|u| u.1).collect();
    run(p, undo, set_path(&["doc", "state", "t", "k", &parent], Some(Value::Array(list))))?;
    let lists = tree(p, "k").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut order = Vec::new();
    flatten(p, &lists, "root", &mut order, 0);
    order.reverse();
    // The array runs from the bottom up.
    for (index, id) in order.into_iter().enumerate() {
        if p.layers.get(index).map(|l| &l.id) != Some(&id) {
            run(p, undo, Command::MoveLayer { id, parent: None, index })?;
        }
    }
    Ok(())
}
