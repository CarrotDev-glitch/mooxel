//! Where the pixels of image and video clips come from. Decoding video is Phase 3; embedded still images are
//! decoded here.

use crate::Frame;
use mx_model::{LayerId, Project};
use serde_json::Value;
use std::collections::BTreeMap;

pub trait MediaSource {
    /// The picture of a media layer at a source time in seconds, with straight alpha. `None` if there is none.
    fn frame(&self, layer: &LayerId, seconds: f64) -> Result<Option<Frame>, String>;

    /// The size of the layer's picture, where [`MediaSource::frame`] returns a smaller stand-in. Layout follows
    /// this size.
    fn natural_size(&self, _layer: &LayerId) -> Option<(u32, u32)> {
        None
    }

    /// The length of the layer's media file in seconds. Needed to loop or reverse a clip that has no `vOut`.
    fn duration(&self, _layer: &LayerId) -> Option<f64> {
        None
    }
}

/// Largest decoded picture, in pixels. The file is not trusted.
const MAX_PIXELS: u64 = 8192 * 8192;

/// The still images embedded in a project.
#[derive(Debug, Default)]
pub struct Stills(BTreeMap<LayerId, (u32, u32, Vec<u8>)>);

impl Stills {
    pub fn new(project: &Project) -> Result<Self, String> {
        let assets = project.assets().map_err(|e| e.to_string())?;
        let mut out = BTreeMap::new();
        for layer in &project.layers {
            let Some(media) = layer.extra.get("media").filter(|m| m["kind"] == "image") else {
                continue;
            };
            let id = layer.extra.get("data").and_then(|d| d.get("assetId")).and_then(Value::as_str);
            let url = id
                .and_then(|id| assets.iter().find(|a| a.id == id))
                .map(|a| a.data.as_str())
                .or_else(|| media["src"].as_str());
            if let Some(url) = url.filter(|u| u.starts_with("data:")) {
                out.insert(layer.id.clone(), decode(url)?);
            }
        }
        Ok(Self(out))
    }
}

fn decode(url: &str) -> Result<(u32, u32, Vec<u8>), String> {
    let (head, body) = url.split_once(',').ok_or("bad data URL")?;
    if !head.ends_with(";base64") {
        return Err("image data is not base64".into());
    }
    let bytes = mx_color::project::base64(body)?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err("image is too large".into());
    }
    let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.into_rgba8();
    Ok((picture.width(), picture.height(), picture.into_raw()))
}

impl MediaSource for Stills {
    fn frame(&self, layer: &LayerId, _seconds: f64) -> Result<Option<Frame>, String> {
        Ok(self.0.get(layer).map(|(width, height, rgba)| Frame {
            width: *width,
            height: *height,
            rgba: rgba.clone(),
        }))
    }
}
