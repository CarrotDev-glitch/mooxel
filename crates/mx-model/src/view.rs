//! Typed reads. Where a `mooxel.project` holds a value twice, these return the copy the editor ends up using.
use crate::{css, Asset, Effect, Error, Format, Geometry, Layer, LayerId, Mask, Media, Project, ThreeD};
use serde::de::DeserializeOwned;
use serde_json::{Number, Value};
use std::collections::BTreeMap;

/// Set by the position controls; the editor keeps these in `state.b`.
pub(crate) const BASE_PROPS: [&str; 7] = ["left", "top", "width", "height", "transform", "opacity", "translate"];

pub(crate) fn camel(name: &str) -> String {
    let mut up = false;
    name.chars()
        .filter_map(|c| {
            if c == '-' {
                up = true;
                None
            } else if std::mem::take(&mut up) {
                Some(c.to_ascii_uppercase())
            } else {
                Some(c)
            }
        })
        .collect()
}

fn kebab(name: &str) -> String {
    name.chars()
        .flat_map(|c| {
            let dash = c.is_ascii_uppercase().then_some('-');
            dash.into_iter().chain([c.to_ascii_lowercase()])
        })
        .collect()
}

fn parse<T: DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|_| Error::Invalid("stored value does not have the expected shape"))
}

impl Project {
    pub(crate) fn require(&self, id: &LayerId) -> Result<&Layer, Error> {
        self.layer(id).ok_or_else(|| Error::NoSuchLayer(id.clone()))
    }

    /// `doc.state.<section>.<id>` of a `mooxel.project`.
    pub(crate) fn state(&self, section: &str, id: &LayerId) -> Option<&Value> {
        self.rest.get("doc")?.get("state")?.get(section)?.get(&id.0)
    }

    /// A `data-*` attribute of a `mooxel.project` layer.
    pub(crate) fn data_attr(&self, id: &LayerId, attr: &str) -> Result<Option<String>, Error> {
        let layer = self.require(id)?;
        let generic = self.state("g", id).and_then(|g| g.get("d"));
        // effect stacks and a few others are not in `state.g`; `state.x` holds those
        let skipped = attr.starts_with("mfx") || matches!(attr, "mfMpath" | "mfOp" | "segOf");
        let value = match generic {
            Some(d) if !skipped => d.get(attr),
            _ => layer.extra.get("data").and_then(|d| d.get(attr)),
        };
        Ok(value.and_then(Value::as_str).map(String::from))
    }

    fn json_attr<T: DeserializeOwned>(&self, id: &LayerId, attr: &str) -> Result<Option<T>, Error> {
        match self.data_attr(id, attr)? {
            None => Ok(None),
            Some(s) if s.is_empty() => Ok(None),
            Some(s) => serde_json::from_str(&s)
                .map(Some)
                .map_err(|_| Error::Invalid("stored value does not have the expected shape")),
        }
    }

    pub fn geometry(&self, id: &LayerId) -> Result<Option<Geometry>, Error> {
        let layer = self.require(id)?;
        match self.format {
            Format::Template => {
                let Some(b) = layer.extra.get("box") else { return Ok(None) };
                let num = |k: &str| b.get(k).and_then(Value::as_number).cloned();
                let need = |k| num(k).ok_or(Error::Invalid("box"));
                if b.as_object().is_some_and(serde_json::Map::is_empty) {
                    return Ok(None);
                }
                Ok(Some(Geometry::Relative {
                    x: need("x")?,
                    y: need("y")?,
                    w: need("w")?,
                    h: num("h"),
                }))
            }
            Format::Project => {
                let style = self.style(id)?;
                let get = |k: &str| style.get(k).cloned().unwrap_or_default();
                Ok(Some(Geometry::Css {
                    left: get("left"),
                    top: get("top"),
                    width: get("width"),
                    height: get("height"),
                    transform: get("transform"),
                    opacity: get("opacity"),
                    translate: get("translate"),
                }))
            }
        }
    }

    /// Style by CSS property name. A `mooxel.project` includes the position properties.
    pub fn style(&self, id: &LayerId) -> Result<BTreeMap<String, String>, Error> {
        let layer = self.require(id)?;
        Ok(match self.format {
            Format::Template => layer
                .extra
                .get("style")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(k, v)| (kebab(k), v.as_str().map_or_else(|| v.to_string(), String::from)))
                .collect(),
            Format::Project => {
                let inline = layer.extra.get("css").and_then(Value::as_str).unwrap_or("");
                let mut map: BTreeMap<_, _> = css::declarations(inline).into_iter().collect();
                if let Some(c) = self.state("g", id).and_then(|g| g.get("c")).and_then(Value::as_str) {
                    map.retain(|k, _| BASE_PROPS.contains(&k.as_str()));
                    map.extend(css::declarations(c));
                }
                if let Some(b) = self.state("b", id) {
                    for p in BASE_PROPS {
                        match b.get(p).and_then(Value::as_str) {
                            Some("") => drop(map.remove(p)),
                            Some(v) => drop(map.insert(p.into(), v.into())),
                            None => {}
                        }
                    }
                }
                map
            }
        })
    }

    pub fn effects(&self, id: &LayerId) -> Result<Vec<Effect>, Error> {
        let layer = self.require(id)?;
        Ok(match self.format {
            Format::Template => layer.extra.get("fx").cloned().map(parse).transpose()?.unwrap_or_default(),
            Format::Project => self.json_attr(id, "mfx")?.unwrap_or_default(),
        })
    }

    pub fn masks(&self, id: &LayerId) -> Result<Vec<Mask>, Error> {
        let layer = self.require(id)?;
        Ok(match self.format {
            Format::Template => layer.extra.get("masks").cloned().map(parse).transpose()?.unwrap_or_default(),
            Format::Project => self.json_attr(id, "mfMasks")?.unwrap_or_default(),
        })
    }

    /// The layer's base blend mode. `None` is normal. Blend keyframes are separate.
    pub fn blend(&self, id: &LayerId) -> Result<Option<String>, Error> {
        let layer = self.require(id)?;
        Ok(match self.format {
            Format::Template => layer.extra.get("blend").and_then(|b| b.get("m")?.as_str()).map(String::from),
            Format::Project => self.data_attr(id, "mfBlend")?,
        })
    }

    /// Which `data-*` attribute holds this layer's 3D definition, if it is a 3D layer.
    pub(crate) fn three_d_attr(&self, id: &LayerId) -> Result<Option<&'static str>, Error> {
        let data = self.require(id)?.extra.get("data");
        Ok(["m3d", "m3cam", "m3light"]
            .into_iter()
            .find(|k| data.is_some_and(|d| d.get(k).is_some())))
    }

    pub fn three_d(&self, id: &LayerId) -> Result<Option<ThreeD>, Error> {
        match self.format {
            Format::Template => self.require(id)?.extra.get("m3").cloned().map(parse).transpose(),
            Format::Project => match self.three_d_attr(id)? {
                Some(attr) => self.json_attr(id, attr),
                None => Ok(None),
            },
        }
    }

    pub fn media(&self, id: &LayerId) -> Result<Option<Media>, Error> {
        self.require(id)?.extra.get("media").cloned().map(parse).transpose()
    }

    pub fn assets(&self) -> Result<Vec<Asset>, Error> {
        self.rest
            .get("assets")
            .cloned()
            .map(parse)
            .transpose()
            .map(Option::unwrap_or_default)
    }

    /// Canvas width the editor's template loader assumes, or the given default.
    pub fn reference_size(&self) -> Option<(Number, Number)> {
        let r = self.rest.get("canvas")?.get("ref")?;
        Some((r.get(0)?.as_number()?.clone(), r.get(1)?.as_number()?.clone()))
    }
}
