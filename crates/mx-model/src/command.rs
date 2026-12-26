use crate::{Asset, Edit, Format, Key, Layer, LayerId, Project};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::{collections::BTreeSet, fmt};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    AddLayer {
        parent: Option<LayerId>,
        index: usize,
        layer: Box<Layer>,
    },
    RemoveLayer {
        id: LayerId,
    },
    /// `index` is the position after the layer has been taken out.
    MoveLayer {
        id: LayerId,
        parent: Option<LayerId>,
        index: usize,
    },
    SetName {
        id: LayerId,
        name: Option<String>,
    },
    /// Set or remove one untyped layer field.
    SetField {
        id: LayerId,
        field: String,
        value: Option<Value>,
    },
    /// Replace one property's keyframes. `None` removes the property.
    SetKeys {
        id: LayerId,
        prop: String,
        keys: Option<Vec<Key>>,
    },
    /// Create or drop a layer's whole key table (used by undo).
    SetKeyTable {
        id: LayerId,
        present: bool,
    },
    SetDuration {
        seconds: Option<Number>,
    },
    /// A typed change to a layer.
    Edit(Edit),
    /// Add an embedded media file to a `mooxel.project`.
    AddAsset {
        index: usize,
        asset: Box<Asset>,
    },
    /// Refused while a layer uses the asset.
    RemoveAsset {
        id: String,
    },
    /// Internal: write one member of the document. Used by typed edits and undo.
    SetPath {
        path: Vec<String>,
        value: Option<Value>,
    },
    /// All or nothing.
    Batch(Vec<Command>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    NoSuchLayer(LayerId),
    DuplicateId(LayerId),
    NotAContainer(LayerId),
    BadIndex(usize),
    Invalid(&'static str),
    NothingToUndo,
    NothingToRedo,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

fn layer_mut<'a>(list: &'a mut [Layer], id: &LayerId) -> Option<&'a mut Layer> {
    for l in list {
        if &l.id == id {
            return Some(l);
        }
        if let Some(found) = l.children.as_mut().and_then(|c| layer_mut(c, id)) {
            return Some(found);
        }
    }
    None
}

/// Where a layer sits: parent and index.
fn locate(list: &[Layer], parent: Option<&LayerId>, id: &LayerId) -> Option<(Option<LayerId>, usize)> {
    for (i, l) in list.iter().enumerate() {
        if &l.id == id {
            return Some((parent.cloned(), i));
        }
        if let Some(found) = locate(l.children.as_deref().unwrap_or(&[]), Some(&l.id), id) {
            return Some(found);
        }
    }
    None
}

fn get_mut<'a>(p: &'a mut Project, id: &LayerId) -> Result<&'a mut Layer, Error> {
    layer_mut(&mut p.layers, id).ok_or_else(|| Error::NoSuchLayer(id.clone()))
}

fn container<'a>(p: &'a mut Project, parent: &Option<LayerId>) -> Result<&'a mut Vec<Layer>, Error> {
    match parent {
        None => Ok(&mut p.layers),
        Some(id) => get_mut(p, id)?.children.as_mut().ok_or_else(|| Error::NotAContainer(id.clone())),
    }
}

fn check_keys(keys: &[Key]) -> Result<(), Error> {
    let mut last = 0.0;
    for k in keys {
        let t = k.time.as_f64().ok_or(Error::Invalid("key time"))?;
        if !(0.0..=3600.0).contains(&t) || t < last {
            return Err(Error::Invalid("keys must be in time order within 0..3600"));
        }
        last = t;
    }
    Ok(())
}

/// Set or remove `path` below `root`, creating objects on the way. Returns the reversing write.
fn write_path(root: &mut Map<String, Value>, path: &[String], value: Option<Value>) -> Result<Command, Error> {
    const BAD: Error = Error::Invalid("path does not lead through objects");
    let (last, parents) = path.split_last().ok_or(BAD)?;
    // how far the path already exists
    let mut at = &*root;
    let mut missing = None;
    for (i, key) in parents.iter().enumerate() {
        match at.get(key) {
            Some(Value::Object(m)) => at = m,
            Some(_) => return Err(BAD),
            None => {
                missing = Some(i);
                break;
            }
        }
    }
    let noop = Command::SetPath {
        path: path.to_vec(),
        value: None,
    };
    if missing.is_some() && value.is_none() {
        return Ok(noop);
    }
    let mut at = root;
    for key in parents {
        at = at
            .entry(key.clone())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or(BAD)?;
    }
    let old = match value {
        Some(v) => at.insert(last.clone(), v),
        None => at.remove(last),
    };
    Ok(match missing {
        Some(i) => Command::SetPath {
            path: path[..=i].to_vec(),
            value: None,
        },
        None => Command::SetPath {
            path: path.to_vec(),
            value: old,
        },
    })
}

fn assets(p: &mut Project) -> Result<&mut Vec<Value>, Error> {
    if p.format != Format::Project {
        return Err(Error::Invalid("templates hold no media"));
    }
    p.rest
        .entry("assets")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or(Error::Invalid("assets is not a list"))
}

fn uses_asset(list: &[Layer], id: &str) -> bool {
    list.iter().any(|l| {
        l.extra.get("data").and_then(|d| d.get("assetId")?.as_str()) == Some(id) || uses_asset(l.children.as_deref().unwrap_or(&[]), id)
    })
}

fn layer_ids(layer: &Layer, out: &mut Vec<LayerId>) {
    out.push(layer.id.clone());
    for c in layer.children.as_deref().unwrap_or(&[]) {
        layer_ids(c, out);
    }
}

impl Command {
    /// Undo already-applied steps, newest first.
    pub(crate) fn roll_back(p: &mut Project, undo: Vec<Command>) {
        for u in undo.into_iter().rev() {
            u.apply(p).expect("the inverse of an applied command applies");
        }
    }

    /// Refuse writes that only undo and typed edits may make: they would leave copies out of step.
    pub(crate) fn check_public(&self, format: Format) -> Result<(), Error> {
        match self {
            Command::SetPath { .. } => Err(Error::Invalid("SetPath is internal")),
            Command::SetField { field, .. } if format == Format::Project && ["css", "data", "html", "media"].contains(&field.as_str()) => {
                Err(Error::Invalid("this field is stored more than once; use a typed edit"))
            }
            Command::Batch(list) => list.iter().try_for_each(|c| c.check_public(format)),
            _ => Ok(()),
        }
    }

    /// Apply to `p` and return the command that reverses it. On error `p` is unchanged.
    pub fn apply(&self, p: &mut Project) -> Result<Command, Error> {
        use Command::*;
        Ok(match self {
            AddLayer { parent, index, layer } => {
                let mut ids: BTreeSet<LayerId> = p.ids().into_iter().collect();
                let mut incoming = Vec::new();
                layer_ids(layer, &mut incoming);
                for id in incoming {
                    if !ids.insert(id.clone()) {
                        return Err(Error::DuplicateId(id));
                    }
                }
                let list = container(p, parent)?;
                if *index > list.len() {
                    return Err(Error::BadIndex(*index));
                }
                list.insert(*index, (**layer).clone());
                RemoveLayer { id: layer.id.clone() }
            }
            RemoveLayer { id } => {
                let (parent, index) = locate(&p.layers, None, id).ok_or_else(|| Error::NoSuchLayer(id.clone()))?;
                let layer = container(p, &parent)?.remove(index);
                AddLayer {
                    parent,
                    index,
                    layer: Box::new(layer),
                }
            }
            MoveLayer { id, parent, index } => {
                let before = p.layers.clone();
                let (old_parent, old_index) = locate(&p.layers, None, id).ok_or_else(|| Error::NoSuchLayer(id.clone()))?;
                let layer = container(p, &old_parent)?.remove(old_index);
                // A destination inside the moved layer no longer exists here, so cycles fail.
                match container(p, parent) {
                    Ok(list) if *index <= list.len() => list.insert(*index, layer),
                    other => {
                        let err = other.err().unwrap_or(Error::BadIndex(*index));
                        p.layers = before;
                        return Err(err);
                    }
                }
                MoveLayer {
                    id: id.clone(),
                    parent: old_parent,
                    index: old_index,
                }
            }
            SetName { id, name } => {
                let old = std::mem::replace(&mut get_mut(p, id)?.name, name.clone());
                SetName { id: id.clone(), name: old }
            }
            SetField { id, field, value } => {
                if ["id", "type", "name", "keys", "layers"].contains(&field.as_str()) {
                    return Err(Error::Invalid("field has its own command"));
                }
                let extra = &mut get_mut(p, id)?.extra;
                let old = match value {
                    Some(v) => extra.insert(field.clone(), v.clone()),
                    None => extra.remove(field),
                };
                SetField {
                    id: id.clone(),
                    field: field.clone(),
                    value: old,
                }
            }
            SetKeys { id, prop, keys } => {
                if let Some(k) = keys {
                    check_keys(k)?;
                }
                let layer = get_mut(p, id)?;
                let had_table = layer.keys.is_some();
                let table = layer.keys.get_or_insert_with(Default::default);
                let old = match keys {
                    Some(k) => table.insert(prop.clone(), k.clone()),
                    None => table.remove(prop),
                };
                let undo = SetKeys {
                    id: id.clone(),
                    prop: prop.clone(),
                    keys: old,
                };
                if had_table {
                    undo
                } else {
                    Batch(vec![
                        undo,
                        SetKeyTable {
                            id: id.clone(),
                            present: false,
                        },
                    ])
                }
            }
            SetKeyTable { id, present } => {
                let layer = get_mut(p, id)?;
                let was = layer.keys.is_some();
                if *present {
                    layer.keys.get_or_insert_with(Default::default);
                } else if layer.keys.as_ref().is_some_and(|k| !k.is_empty()) {
                    return Err(Error::Invalid("key table is not empty"));
                } else {
                    layer.keys = None;
                }
                SetKeyTable {
                    id: id.clone(),
                    present: was,
                }
            }
            SetDuration { seconds } => {
                if let Some(s) = seconds {
                    if !s.as_f64().is_some_and(|v| (1.0..=600.0).contains(&v)) {
                        return Err(Error::Invalid("duration must be 1..600 s"));
                    }
                }
                SetDuration {
                    seconds: std::mem::replace(&mut p.duration, seconds.clone()),
                }
            }
            Edit(e) => e.apply(p)?,
            AddAsset { index, asset } => {
                if asset.id.is_empty()
                    || !["data:video/", "data:audio/", "data:image/"]
                        .iter()
                        .any(|t| asset.data.starts_with(t))
                {
                    return Err(Error::Invalid("asset needs an id and a media data URL"));
                }
                if p.assets()?.iter().any(|a| a.id == asset.id) {
                    return Err(Error::Invalid("asset id already used"));
                }
                let value = serde_json::to_value(asset).map_err(|_| Error::Invalid("asset"))?;
                let had = p.rest.contains_key("assets");
                let list = assets(p)?;
                if *index > list.len() {
                    return Err(Error::BadIndex(*index));
                }
                list.insert(*index, value);
                let undo = RemoveAsset { id: asset.id.clone() };
                if had {
                    undo
                } else {
                    Batch(vec![
                        undo,
                        SetPath {
                            path: vec!["assets".into()],
                            value: None,
                        },
                    ])
                }
            }
            RemoveAsset { id } => {
                if uses_asset(&p.layers, id) {
                    return Err(Error::Invalid("asset is in use"));
                }
                let list = assets(p)?;
                let index = list
                    .iter()
                    .position(|a| a.get("id").and_then(Value::as_str) == Some(id))
                    .ok_or(Error::Invalid("no such asset"))?;
                let asset = serde_json::from_value(list[index].clone()).map_err(|_| Error::Invalid("asset"))?;
                list.remove(index);
                AddAsset {
                    index,
                    asset: Box::new(asset),
                }
            }
            SetPath { path, value } => write_path(&mut p.rest, path, value.clone())?,
            Batch(list) => {
                let mut undo = Vec::with_capacity(list.len());
                for c in list {
                    match c.apply(p) {
                        Ok(u) => undo.push(u),
                        Err(e) => {
                            Command::roll_back(p, undo);
                            return Err(e);
                        }
                    }
                }
                undo.reverse();
                Batch(undo)
            }
        })
    }
}
