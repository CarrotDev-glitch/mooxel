//! Typed forms of what the files keep as loose JSON. Unknown members are carried in `extra`,
//! and numbers stay `serde_json::Number`.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

/// Position and size, in the units of the file the project came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Geometry {
    /// Templates: fractions of the artboard or parent composition.
    Relative {
        x: Number,
        y: Number,
        w: Number,
        h: Option<Number>,
    },
    /// `mooxel.project`: CSS text on the editor's artboard. Empty means not set.
    Css {
        left: String,
        top: String,
        width: String,
        height: String,
        transform: String,
        opacity: String,
        translate: String,
    },
}

/// One entry of a layer effect stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<String>,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub p: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Points, each a list of numbers.
    #[serde(default)]
    pub pts: Vec<Vec<Number>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A 3D object, camera or light.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreeD {
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub p: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The media element of a `mooxel.project` layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub kind: String,
    pub w: Number,
    pub h: Number,
    #[serde(default)]
    pub data: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An embedded media file of a `mooxel.project`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// A `data:` URL.
    pub data: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
