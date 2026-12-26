use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LayerId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    /// `motionforge.template`
    Template,
    /// `mooxel.project` v1
    Project,
}

/// A keyframe. `time` and `value` stay as JSON numbers so `1` is never rewritten as `1.0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub time: Number,
    pub value: Number,
    pub ease: Option<String>,
    #[serde(default)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub kind: Option<String>,
    pub name: Option<String>,
    /// Animated properties. `None` means the source had no key table at all.
    pub keys: Option<BTreeMap<String, Vec<Key>>>,
    /// Child layers of a composition.
    pub children: Option<Vec<Layer>>,
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format: Format,
    pub duration: Option<Number>,
    pub layers: Vec<Layer>,
    /// Everything else in the source document.
    pub rest: Map<String, Value>,
    /// Layer ids present when the file was imported, used to clean up references on export.
    pub imported_ids: Vec<LayerId>,
}

impl Project {
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        fn find<'a>(list: &'a [Layer], id: &LayerId) -> Option<&'a Layer> {
            list.iter().find_map(|l| {
                if &l.id == id {
                    Some(l)
                } else {
                    find(l.children.as_deref().unwrap_or(&[]), id)
                }
            })
        }
        find(&self.layers, id)
    }

    pub fn ids(&self) -> Vec<LayerId> {
        fn walk(list: &[Layer], out: &mut Vec<LayerId>) {
            for l in list {
                out.push(l.id.clone());
                walk(l.children.as_deref().unwrap_or(&[]), out);
            }
        }
        let mut out = Vec::new();
        walk(&self.layers, &mut out);
        out
    }
}
